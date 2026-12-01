//! Settings › Agents against a fake core: the agent definitions it lists and Rescan, and
//! the form that adds, edits and removes a custom agent, what it sends the core, and what a
//! refusal leaves.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::path::PathBuf;
use std::rc::Rc;

use dailies_core::api::{AgentEdit, NewAgent};
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView};
use gio::prelude::*;

use dailies_linux_model::{
    AgentArgument, AgentForm, AgentList, AgentRow, Agents, ArgumentList, Dialog, HostModel,
    PromptChoice, ResumeChoice,
};

use crate::fake::{FakeCore, aider, invalid, project};

/// A model running on a core with the project `shop`.
async fn running() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    (core, model)
}

/// Opens Settings, and returns its agents once they were listed.
async fn open(model: &HostModel) -> Agents {
    model.open_settings().await;
    assert_eq!(model.dialog(), Dialog::Settings);
    model.settings().expect("Settings is open").agents()
}

/// The rows `agents` lists.
fn rows(agents: &Agents) -> Vec<AgentRow> {
    match agents.list() {
        AgentList::Loaded(rows) => rows,
        other => panic!("the agents aren't listed: {other:?}"),
    }
}

/// The names `agents` lists, in order.
fn names(agents: &Agents) -> Vec<String> {
    rows(agents).into_iter().map(|row| row.name).collect()
}

/// The values of the arguments `list` holds, in order.
fn values(list: &gio::ListStore) -> Vec<String> {
    list.iter::<AgentArgument>()
        .map(|argument| argument.expect("an argument").value())
        .collect()
}

/// Opens Add custom agent, with Name `name` and Command `command`.
fn add_form(agents: &Agents, name: &str, command: &str) -> AgentForm {
    agents.add();
    let form = agents.form().expect("the form is open");
    form.set_name(name);
    form.set_command(command);
    form
}

/// What adding `name` with `command` and nothing else sends.
fn plain(name: &str, command: &str) -> NewAgent {
    NewAgent {
        name: name.to_owned(),
        command: command.to_owned(),
        arguments: Vec::new(),
        prompt: PromptArgumentView::None,
        resume: ResumeArgumentView::None,
    }
}

#[glib::async_test]
async fn settings_lists_every_agent_definition_with_its_command_line_and_where_it_was_found() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());

    let agents = open(&model).await;

    assert_eq!(
        rows(&agents),
        [
            AgentRow {
                key: "claude".to_owned(),
                name: "Claude Code".to_owned(),
                is_built_in: true,
                command_line: "claude".to_owned(),
                found: Some("/usr/bin/claude".to_owned()),
            },
            AgentRow {
                key: "codex".to_owned(),
                name: "Codex".to_owned(),
                is_built_in: true,
                command_line: "codex".to_owned(),
                found: None,
            },
            AgentRow {
                key: "gemini".to_owned(),
                name: "Gemini CLI".to_owned(),
                is_built_in: true,
                command_line: "gemini".to_owned(),
                found: Some("/usr/bin/gemini".to_owned()),
            },
            AgentRow {
                key: "aider".to_owned(),
                name: "Aider".to_owned(),
                is_built_in: false,
                command_line: "aider --no-git".to_owned(),
                found: None,
            },
        ]
    );
    assert!(!agents.is_loading());
}

#[glib::async_test]
async fn the_agents_are_loading_until_settings_lists_them() {
    let (core, model) = running().await;
    let answer = core.hold_agents();
    let opening = model.clone();
    let opened = glib::spawn_future_local(async move { opening.open_settings().await });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;

    let agents = model.settings().expect("Settings is open").agents();
    assert_eq!(agents.list(), AgentList::Loading);
    assert!(agents.is_loading());

    answer.send(()).await.expect("the listing waits");
    opened.await.expect("Settings opens");
    assert!(!agents.is_loading());
    assert_eq!(names(&agents).len(), 3);
}

#[glib::async_test]
async fn a_failed_listing_shows_the_cores_message() {
    let (core, model) = running().await;
    core.agents_problem
        .replace(Some(invalid("could not look for the agents")));

    let agents = open(&model).await;

    assert_eq!(
        agents.list(),
        AgentList::Failed("could not look for the agents".to_owned())
    );
}

#[glib::async_test]
async fn rescan_lists_the_agents_again_so_an_agent_installed_meanwhile_turns_detected() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    assert_eq!(core.agent_reads(), 1);
    core.agents.borrow_mut()[1].found = Some(PathBuf::from("/opt/codex/bin/codex"));

    agents.load().await;

    assert_eq!(core.agent_reads(), 2);
    assert_eq!(
        rows(&agents)[1].found.as_deref(),
        Some("/opt/codex/bin/codex")
    );
}

#[glib::async_test]
async fn rescan_while_it_lists_asks_the_core_once() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let answer = core.hold_agents();

    let listing = agents.clone();
    let listed = glib::spawn_future_local(async move { listing.load().await });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    assert!(agents.is_loading());
    assert_eq!(names(&agents).len(), 3);
    agents.load().await;
    answer.send(()).await.expect("the listing waits");
    listed.await.expect("listing ends");

    assert_eq!(core.agent_reads(), 2);
}

#[glib::async_test]
async fn a_rescan_that_works_again_replaces_the_failure_with_the_list() {
    let (core, model) = running().await;
    core.agents_problem
        .replace(Some(invalid("could not look for the agents")));
    let agents = open(&model).await;

    core.agents_problem.replace(None);
    agents.load().await;

    assert_eq!(names(&agents), ["Claude Code", "Codex", "Gemini CLI"]);
}

#[glib::async_test]
async fn adding_a_custom_agent_sends_what_was_typed_then_closes_the_form_and_lists_it() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let form = add_form(&agents, "Aider", "aider");
    for value in ["--yes", "--no-git"] {
        form.add_argument(ArgumentList::Command).set_value(value);
    }
    let last = form
        .arguments()
        .item(1)
        .and_downcast::<AgentArgument>()
        .expect("two arguments");
    form.move_argument(&last, -1);
    form.set_prompt(PromptChoice::Flag);
    form.set_flag("--message");
    form.set_resume(ResumeChoice::Latest);
    form.add_argument(ArgumentList::Resume)
        .set_value("--restore");

    form.save().await;

    assert_eq!(
        *core.new_agents.borrow(),
        [NewAgent {
            name: "Aider".to_owned(),
            command: "aider".to_owned(),
            arguments: vec!["--no-git".to_owned(), "--yes".to_owned()],
            prompt: PromptArgumentView::Flag {
                flag: "--message".to_owned()
            },
            resume: ResumeArgumentView::Latest {
                arguments: vec!["--restore".to_owned()]
            },
        }]
    );
    assert_eq!(agents.form(), None);
    assert_eq!(
        names(&agents),
        ["Claude Code", "Codex", "Gemini CLI", "Aider"]
    );
    assert_eq!(rows(&agents)[3].command_line, "aider --no-git --yes");
}

#[glib::async_test]
async fn the_form_sends_only_the_picked_prompt_argument_and_keeps_the_flag_typed_meanwhile() {
    let (core, model) = running().await;
    let agents = open(&model).await;

    for (index, choice) in [
        PromptChoice::None,
        PromptChoice::Positional,
        PromptChoice::Flag,
    ]
    .into_iter()
    .enumerate()
    {
        let form = add_form(&agents, &format!("Agent {index}"), "agent");
        form.set_prompt(PromptChoice::Flag);
        form.set_flag("--prompt");
        form.set_prompt(choice);
        assert_eq!(form.flag(), "--prompt");
        form.save().await;
    }

    let sent: Vec<_> = core
        .new_agents
        .borrow()
        .iter()
        .map(|agent| agent.prompt.clone())
        .collect();
    assert_eq!(
        sent,
        [
            PromptArgumentView::None,
            PromptArgumentView::Positional,
            PromptArgumentView::Flag {
                flag: "--prompt".to_owned()
            },
        ]
    );
}

#[glib::async_test]
async fn the_form_sends_only_the_picked_resume_argument_and_keeps_the_others_typed_meanwhile() {
    let (core, model) = running().await;
    let agents = open(&model).await;

    for (index, choice) in [
        ResumeChoice::None,
        ResumeChoice::Latest,
        ResumeChoice::Exact,
    ]
    .into_iter()
    .enumerate()
    {
        let form = add_form(&agents, &format!("Agent {index}"), "agent");
        form.set_resume(ResumeChoice::Latest);
        form.add_argument(ArgumentList::Resume)
            .set_value("--continue");
        form.set_resume(ResumeChoice::Exact);
        form.set_start_flag("--session-id");
        form.set_resume_flag("--resume");
        form.set_resume(choice);
        assert_eq!(values(&form.resume_arguments()), ["--continue"]);
        assert_eq!(form.start_flag(), "--session-id");
        form.save().await;
    }

    let sent: Vec<_> = core
        .new_agents
        .borrow()
        .iter()
        .map(|agent| agent.resume.clone())
        .collect();
    assert_eq!(
        sent,
        [
            ResumeArgumentView::None,
            ResumeArgumentView::Latest {
                arguments: vec!["--continue".to_owned()]
            },
            ResumeArgumentView::Exact {
                start_flag: "--session-id".to_owned(),
                resume_flag: "--resume".to_owned(),
            },
        ]
    );
}

#[glib::async_test]
async fn arguments_are_sent_as_typed_and_can_be_removed_and_moved_within_the_list() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let form = add_form(&agents, "Aider", "aider");
    let first = form.add_argument(ArgumentList::Command);
    first.set_value("--model sonnet");
    let second = form.add_argument(ArgumentList::Command);
    second.set_value("--yes");
    let third = form.add_argument(ArgumentList::Command);
    third.set_value("--dark-mode");

    form.move_argument(&first, -1);
    form.move_argument(&third, 1);
    assert_eq!(
        values(&form.arguments()),
        ["--model sonnet", "--yes", "--dark-mode"]
    );
    form.remove_argument(&second);
    form.save().await;

    assert_eq!(
        core.new_agents.borrow()[0].arguments,
        ["--model sonnet", "--dark-mode"]
    );
}

#[glib::async_test]
async fn save_waits_for_a_name_and_a_command() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    agents.add();
    let form = agents.form().expect("the form is open");
    assert!(!form.can_save());

    form.set_name("Aider");
    assert!(!form.can_save());
    form.save().await;
    assert!(core.new_agents.borrow().is_empty());

    form.set_command("aider");
    assert!(form.can_save());
}

#[glib::async_test]
async fn a_refused_add_keeps_the_form_open_with_the_cores_message_and_what_was_typed() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let form = add_form(&agents, "claude code", "claude");
    core.agent_change_refusal
        .replace(Some(invalid("an agent is already named Claude Code")));

    form.save().await;

    assert_eq!(agents.form().as_ref(), Some(&form));
    assert_eq!(
        form.problem().as_deref(),
        Some("an agent is already named Claude Code")
    );
    assert_eq!(form.name(), "claude code");
    assert_eq!(form.command(), "claude");
    assert_eq!(core.agent_reads(), 1);
    assert_eq!(names(&agents), ["Claude Code", "Codex", "Gemini CLI"]);

    core.agent_change_refusal.replace(None);
    form.set_name("Claude Two");
    form.save().await;

    assert_eq!(agents.form(), None);
    assert_eq!(
        *core.new_agents.borrow(),
        [
            plain("claude code", "claude"),
            plain("Claude Two", "claude")
        ]
    );
}

#[glib::async_test]
async fn the_form_waits_while_it_saves_and_cannot_be_closed_meanwhile() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let form = add_form(&agents, "Aider", "aider");
    let answer = core.hold_agent_changes();

    let saving = form.clone();
    let saved = glib::spawn_future_local(async move { saving.save().await });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    assert!(form.is_saving());
    agents.close_form();
    assert_eq!(agents.form().as_ref(), Some(&form));
    form.save().await;

    answer.send(()).await.expect("the add waits");
    saved.await.expect("saving ends");
    assert!(!form.is_saving());
    assert_eq!(agents.form(), None);
    assert_eq!(*core.calls.borrow(), ["add-agent Aider"]);
}

#[glib::async_test]
async fn closing_the_form_sends_nothing() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    add_form(&agents, "Aider", "aider");

    agents.close_form();

    assert_eq!(agents.form(), None);
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn editing_a_custom_agent_fills_the_form_with_it_and_its_key() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;

    agents.edit("aider");

    let form = agents.form().expect("the form is open");
    assert_eq!(form.key().as_deref(), Some("aider"));
    assert_eq!(form.name(), "Aider");
    assert_eq!(form.command(), "aider");
    assert_eq!(values(&form.arguments()), ["--no-git"]);
    assert_eq!(form.prompt(), PromptChoice::Flag);
    assert_eq!(form.flag(), "--message");
    assert_eq!(form.resume(), ResumeChoice::Exact);
    assert_eq!(form.start_flag(), "--session-id");
    assert_eq!(form.resume_flag(), "--resume");
    assert!(form.can_save());
}

#[glib::async_test]
async fn saving_an_edit_sends_every_field_as_an_agent_edit_and_lists_the_change() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;
    agents.edit("aider");
    let form = agents.form().expect("the form is open");
    form.set_name("Aider Chat");
    form.set_prompt(PromptChoice::Positional);
    form.set_resume(ResumeChoice::None);

    form.save().await;

    assert_eq!(
        *core.agent_edits.borrow(),
        [(
            "aider".to_owned(),
            AgentEdit {
                name: Some("Aider Chat".to_owned()),
                command: Some("aider".to_owned()),
                arguments: Some(vec!["--no-git".to_owned()]),
                prompt: Some(PromptArgumentView::Positional),
                resume: Some(ResumeArgumentView::None),
            }
        )]
    );
    assert!(core.new_agents.borrow().is_empty());
    assert_eq!(agents.form(), None);
    assert_eq!(rows(&agents)[3].name, "Aider Chat");
    assert_eq!(rows(&agents)[3].key, "aider");
}

#[glib::async_test]
async fn saving_an_edit_sends_the_flag_and_the_resume_flags_it_was_filled_with() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;
    agents.edit("aider");
    let form = agents.form().expect("the form is open");
    form.set_resume_flag("--restore");

    form.save().await;

    let (_, edit) = core.agent_edits.borrow()[0].clone();
    assert_eq!(
        edit.prompt,
        Some(PromptArgumentView::Flag {
            flag: "--message".to_owned()
        })
    );
    assert_eq!(
        edit.resume,
        Some(ResumeArgumentView::Exact {
            start_flag: "--session-id".to_owned(),
            resume_flag: "--restore".to_owned(),
        })
    );
}

#[glib::async_test]
async fn an_agent_added_while_the_agents_are_listed_is_listed_once_the_form_closes() {
    let (core, model) = running().await;
    let answer = core.hold_agents();
    let opening = model.clone();
    let opened = glib::spawn_future_local(async move { opening.open_settings().await });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    let agents = model.settings().expect("Settings is open").agents();
    let form = add_form(&agents, "Aider", "aider");

    let saving = form.clone();
    let saved = glib::spawn_future_local(async move { saving.save().await });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    // The listing from before the add, then the one that has the agent.
    for _ in 0..2 {
        answer.send(()).await.expect("the listing waits");
        glib::timeout_future(std::time::Duration::from_millis(10)).await;
    }
    opened.await.expect("Settings opens");
    saved.await.expect("saving ends");

    assert_eq!(agents.form(), None);
    assert_eq!(
        names(&agents),
        ["Claude Code", "Codex", "Gemini CLI", "Aider"]
    );
}

#[glib::async_test]
async fn a_refused_edit_keeps_the_form_open_and_the_list_as_it_was() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;
    agents.edit("aider");
    let form = agents.form().expect("the form is open");
    form.set_name(" ");
    core.agent_change_refusal
        .replace(Some(invalid("an agent's name can't be empty")));

    form.save().await;

    assert_eq!(agents.form().as_ref(), Some(&form));
    assert_eq!(
        form.problem().as_deref(),
        Some("an agent's name can't be empty")
    );
    assert_eq!(form.name(), " ");
    assert_eq!(rows(&agents)[3].name, "Aider");
}

#[glib::async_test]
async fn built_in_agents_open_no_form() {
    let (core, model) = running().await;
    let agents = open(&model).await;

    agents.edit("claude");

    assert_eq!(agents.form(), None);
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn the_add_form_has_no_key_and_offers_no_remove() {
    let (core, model) = running().await;
    let agents = open(&model).await;
    let form = add_form(&agents, "Aider", "aider");

    form.remove().await;

    assert_eq!(form.key(), None);
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn removing_a_custom_agent_takes_it_out_of_the_list_and_closes_the_form() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;
    agents.edit("aider");
    let form = agents.form().expect("the form is open");

    form.remove().await;

    assert_eq!(*core.calls.borrow(), ["remove-agent aider"]);
    assert_eq!(agents.form(), None);
    assert_eq!(names(&agents), ["Claude Code", "Codex", "Gemini CLI"]);
}

#[glib::async_test]
async fn a_refused_remove_keeps_the_form_open_with_the_cores_message() {
    let (core, model) = running().await;
    core.agents.borrow_mut().push(aider());
    let agents = open(&model).await;
    agents.edit("aider");
    let form = agents.form().expect("the form is open");
    core.agent_change_refusal
        .replace(Some(invalid("the store couldn't be written")));

    form.remove().await;

    assert_eq!(agents.form().as_ref(), Some(&form));
    assert_eq!(
        form.problem().as_deref(),
        Some("the store couldn't be written")
    );
    assert_eq!(names(&agents).len(), 4);
}

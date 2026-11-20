//! Claude Code's hooks (AG-5): the `--settings` JSON that makes the built-in Claude Code
//! agent report its agent state to the control endpoint, and what each hook event it
//! reports means for that state.
//!
//! The hooks are `http` hooks: Claude Code POSTs each hook's JSON input to the session's
//! hook route, with the launch's hook token from `$DAILIES_HOOK_TOKEN` as a bearer token.
//! The settings are passed inline, so nothing is written to the worktree and the user's own
//! Claude Code settings, hooks included, keep working: Claude Code merges hooks from every
//! source.

use dailies_domain::agent::AgentState;
use serde::Deserialize;
use serde_json::{Value, json};

/// The variable that holds a launch's hook token, in the agent's environment only.
pub const TOKEN_VARIABLE: &str = "DAILIES_HOOK_TOKEN";

/// Seconds Claude Code waits for the host to answer a hook. Short, so a host that is gone
/// or slow never holds up the agent: a hook that fails or times out is skipped.
const TIMEOUT_SECONDS: u64 = 3;

/// The hook events that can change the agent state, the ones the settings hook.
const EVENTS: [&str; 9] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Elicitation",
    "Notification",
    "Stop",
    "StopFailure",
];

/// The variables a Claude Code session gives the commands it runs. A host started from one,
/// as from its terminal, inherits them, and an agent launched with them acts as a child of
/// that session: Claude Code then saves no conversation of its own, so it can't be resumed
/// (AG-7). None is the user's own setting, such as `CLAUDE_CONFIG_DIR`, which is kept.
pub const SESSION_VARIABLES: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
];

/// The arguments that make Claude Code report its state to `url`, the session's hook
/// route: `--settings` and the settings JSON.
pub fn launch_arguments(url: &str) -> [String; 2] {
    ["--settings".to_owned(), settings(url)]
}

/// The settings JSON that adds an `http` hook to `url` for every event that can change the
/// agent state. Each sends the hook token from [`TOKEN_VARIABLE`], so the token itself is
/// never in the agent's arguments, and leaves `onFailure` at its default, `continue`.
pub fn settings(url: &str) -> String {
    let hook = json!({
        "type": "http",
        "url": url,
        "headers": {"Authorization": format!("Bearer ${TOKEN_VARIABLE}")},
        "allowedEnvVars": [TOKEN_VARIABLE],
        "timeout": TIMEOUT_SECONDS,
    });
    let hooks: serde_json::Map<String, Value> = EVENTS
        .iter()
        .map(|event| ((*event).to_owned(), json!([{"hooks": [hook.clone()]}])))
        .collect();
    json!({"hooks": hooks}).to_string()
}

/// The fields of a hook's JSON input that say what happened; the rest is ignored.
#[derive(Debug, Deserialize)]
struct HookInput {
    hook_event_name: String,
    #[serde(default)]
    notification_type: Option<String>,
    /// Set when the event fired in a subagent or a teammate, not the main agent.
    #[serde(default)]
    agent_id: Option<String>,
}

/// The agent state a hook event's JSON input means, or `None` when it changes nothing: an
/// event that says nothing about the state, a subagent's stop, or input that isn't a hook
/// event at all. Only the main agent's stop ends the session's turn; a subagent that waits
/// for a permission still needs the user.
pub fn state_after(input: &[u8]) -> Option<AgentState> {
    let input: HookInput = serde_json::from_slice(input).ok()?;
    let in_subagent = input.agent_id.is_some_and(|id| !id.is_empty());
    match input.hook_event_name.as_str() {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure" => {
            Some(AgentState::Working)
        }
        "PermissionRequest" | "Elicitation" => Some(AgentState::NeedsInput),
        "Notification" => match input.notification_type.as_deref() {
            Some("permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog") => {
                Some(AgentState::NeedsInput)
            }
            _ => None,
        },
        "Stop" if !in_subagent => Some(AgentState::Done),
        "StopFailure" if !in_subagent => Some(AgentState::Error),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const URL: &str = "http://127.0.0.1:4242/v1/sessions/shop/feat-x/agent/hook";

    fn state(input: &Value) -> Option<AgentState> {
        state_after(input.to_string().as_bytes())
    }

    #[test]
    fn each_hook_event_maps_to_its_agent_state() {
        let cases = [
            ("UserPromptSubmit", AgentState::Working),
            ("PreToolUse", AgentState::Working),
            ("PostToolUse", AgentState::Working),
            ("PostToolUseFailure", AgentState::Working),
            ("PermissionRequest", AgentState::NeedsInput),
            ("Elicitation", AgentState::NeedsInput),
            ("Stop", AgentState::Done),
            ("StopFailure", AgentState::Error),
        ];
        for (event, expected) in cases {
            let input = json!({
                "session_id": "abc",
                "hook_event_name": event,
                "tool_input": {"command": "ls"},
            });
            assert_eq!(state(&input), Some(expected), "{event}");
        }
    }

    #[test]
    fn a_notification_that_waits_for_the_user_means_needs_input() {
        for kind in [
            "permission_prompt",
            "elicitation_dialog",
            "elicitation_url_dialog",
        ] {
            let input = json!({"hook_event_name": "Notification", "notification_type": kind});
            assert_eq!(state(&input), Some(AgentState::NeedsInput), "{kind}");
        }
    }

    #[test]
    fn other_events_and_notifications_change_nothing() {
        for event in [
            "SessionStart",
            "SessionEnd",
            "SubagentStop",
            "PreCompact",
            "SomeEventNotYetInvented",
        ] {
            assert_eq!(state(&json!({"hook_event_name": event})), None, "{event}");
        }
        for kind in ["idle_prompt", "auth_success", "agent_completed"] {
            let input = json!({"hook_event_name": "Notification", "notification_type": kind});
            assert_eq!(state(&input), None, "{kind}");
        }
        assert_eq!(state(&json!({"hook_event_name": "Notification"})), None);
    }

    #[test]
    fn a_subagents_stop_never_ends_the_session_but_its_other_events_count() {
        for event in ["Stop", "StopFailure"] {
            let input =
                json!({"hook_event_name": event, "agent_id": "a1", "agent_type": "Explore"});
            assert_eq!(state(&input), None, "{event}");
        }
        let permission = json!({"hook_event_name": "PermissionRequest", "agent_id": "a1"});
        assert_eq!(state(&permission), Some(AgentState::NeedsInput));
        let tool = json!({"hook_event_name": "PreToolUse", "agent_id": "a1"});
        assert_eq!(state(&tool), Some(AgentState::Working));
    }

    #[test]
    fn input_that_isnt_a_hook_event_changes_nothing() {
        for input in [
            &b""[..],
            b"not json",
            b"[]",
            b"{}",
            b"{\"hook_event_name\": 3}",
        ] {
            assert_eq!(
                state_after(input),
                None,
                "{}",
                String::from_utf8_lossy(input)
            );
        }
    }

    #[test]
    fn the_settings_add_an_http_hook_with_the_token_variable_for_every_mapped_event() {
        let settings: Value = serde_json::from_str(&settings(URL)).unwrap();

        let hooks = settings["hooks"].as_object().unwrap();
        let mut events: Vec<&str> = hooks.keys().map(String::as_str).collect();
        events.sort_unstable();
        assert_eq!(
            events,
            [
                "Elicitation",
                "Notification",
                "PermissionRequest",
                "PostToolUse",
                "PostToolUseFailure",
                "PreToolUse",
                "Stop",
                "StopFailure",
                "UserPromptSubmit",
            ]
        );
        for (event, groups) in hooks {
            let groups = groups.as_array().unwrap();
            assert_eq!(groups.len(), 1, "{event}");
            let handlers = groups[0]["hooks"].as_array().unwrap();
            assert_eq!(handlers.len(), 1, "{event}");
            let hook = &handlers[0];
            assert_eq!(hook["type"], "http", "{event}");
            assert_eq!(hook["url"], URL, "{event}");
            assert_eq!(
                hook["headers"],
                json!({"Authorization": "Bearer $DAILIES_HOOK_TOKEN"}),
                "{event}"
            );
            assert_eq!(
                hook["allowedEnvVars"],
                json!(["DAILIES_HOOK_TOKEN"]),
                "{event}"
            );
            let timeout = hook["timeout"].as_u64().unwrap();
            assert!((1..=5).contains(&timeout), "{event}: timeout {timeout}");
            assert_ne!(hook["onFailure"], "block", "{event}");
        }
    }

    #[test]
    fn the_launch_arguments_pass_the_settings_inline() {
        let [flag, json] = launch_arguments(URL);
        assert_eq!(flag, "--settings");
        assert_eq!(json, settings(URL));
    }
}

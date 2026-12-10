//! Codex's hooks: the `-c` arguments that make the built-in Codex report the id of each
//! conversation it starts or resumes (AG-7), as Codex can't be given one at launch, and its
//! agent state (AG-5), and what each of its hook events means for that state.
//!
//! They are command hooks, one per event, passed on the command line only: Dailies never
//! writes Codex's `config.toml`, `hooks.json` or trust state, and the user's own hooks keep
//! working, as Codex runs the hooks of each of its config layers, the command line's
//! included. Every event runs the same command, which posts the hook's JSON input to the
//! session's hook route, from [`URL_VARIABLE`], with the launch's hook token from
//! [`TOKEN_VARIABLE`] as a bearer token. Both come from the agent's environment, so the
//! token is in no process's arguments, and the hooks never change from launch to launch.
//!
//! Codex runs a hook only once the user trusted it: a launch with new or changed hooks
//! shows Codex's own review of them, and Codex saves the user's choice per hook. As the
//! hooks never change, that review comes once per change of them in Dailies; adding the
//! state events brought it back once for users who had trusted the `SessionStart` hook
//! alone. A launch whose hooks don't run reports nothing: the session resumes with Codex's
//! picker, and its agent state stays a guess.

use dailies_domain::agent::AgentState;
use serde::Deserialize;

use crate::hooks::{TOKEN_VARIABLE, URL_VARIABLE};

/// The fields of a Codex hook's JSON input that say what happened; the rest is ignored.
#[derive(Debug, Deserialize)]
struct HookInput {
    hook_event_name: String,
    /// Set on the events of a subagent, whose `session_id` is its parent's.
    #[serde(default)]
    agent_id: Option<String>,
}

/// The agent state a Codex hook event's JSON input means, or `None` when it changes
/// nothing: an event that says nothing about the state, a subagent's stop, or input that
/// isn't a hook event at all. Codex has its own events, so its own mapping: it reports a
/// subagent's stop as `SubagentStop`, has no failed-turn event, and its `Interrupt` ends a
/// turn the user stopped themselves, so it is done, as after `Stop`, rather than waiting
/// on a user who is already there.
pub fn state_after(input: &[u8]) -> Option<AgentState> {
    let input: HookInput = serde_json::from_slice(input).ok()?;
    let in_subagent = input.agent_id.is_some_and(|id| !id.is_empty());
    match input.hook_event_name.as_str() {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some(AgentState::Working),
        "PermissionRequest" => Some(AgentState::NeedsInput),
        "Stop" if !in_subagent => Some(AgentState::Done),
        "Interrupt" => Some(AgentState::Done),
        _ => None,
    }
}

/// Seconds Codex waits for a hook. Short, so a host that is gone or slow never holds up the
/// agent, and no more than Codex allows an `Interrupt` hook; curl gives up a second sooner,
/// so the hook itself never times out.
const TIMEOUT_SECONDS: u64 = 3;

/// The Codex events that are hooked: `SessionStart` for the conversation, and every event
/// [`state_after`] maps to a state. A subagent's stop changes nothing, so it isn't hooked.
const EVENTS: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Interrupt",
    "Stop",
];

/// The arguments that make Codex report its conversation and its state to the URL in
/// [`URL_VARIABLE`]: for each of [`EVENTS`], `-c` and its hook, as a dotted key and its
/// TOML value. Every launch gets the same ones, so Codex reviews them only when they
/// change.
pub fn launch_arguments() -> Vec<String> {
    // A JSON string is a TOML basic string: both escape `"` and `\` the same way.
    let command = serde_json::Value::from(command()).to_string();
    EVENTS
        .iter()
        .flat_map(|event| {
            [
                "-c".to_owned(),
                format!(
                    "hooks.{event}=[{{hooks=[{{type=\"command\",command={command},\
                     timeout={TIMEOUT_SECONDS}}}]}}]"
                ),
            ]
        })
        .collect()
}

/// The hook's command. Codex runs it with the user's login shell, so it is one `sh -c`
/// script that any shell runs the same. The script keeps the hook's input, its stdin, as
/// fd 3, and `printf`, a shell builtin, hands curl the bearer header on its stdin, so the
/// token is never in any process's arguments. curl posts the input to the hook route
/// (`--header @-` needs curl 7.55). The script prints nothing, as Codex would hand its
/// output to the model, and always succeeds, so a host that is gone never shows up as a
/// failed hook.
fn command() -> String {
    format!(
        "sh -c 'exec 3<&0; \
         printf \"Authorization: Bearer %s\\n\" \"${TOKEN_VARIABLE}\" | \
         curl --silent --max-time {max_time} --output /dev/null --header @- \
         --header \"Content-Type: application/json\" --data-binary @/dev/fd/3 \
         \"${URL_VARIABLE}\"; exit 0'",
        max_time = TIMEOUT_SECONDS - 1
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn state(input: &Value) -> Option<AgentState> {
        state_after(input.to_string().as_bytes())
    }

    #[test]
    fn each_codex_hook_event_maps_to_its_agent_state() {
        let cases = [
            ("UserPromptSubmit", AgentState::Working),
            ("PreToolUse", AgentState::Working),
            ("PostToolUse", AgentState::Working),
            ("PermissionRequest", AgentState::NeedsInput),
            ("Interrupt", AgentState::Done),
            ("Stop", AgentState::Done),
        ];
        for (event, expected) in cases {
            let input = json!({
                "session_id": "01a22cce-ff15-7c43-954b-ee43cdfd828d",
                "turn_id": "t1",
                "hook_event_name": event,
                "cwd": "/repo",
                "model": "gpt-5",
                "permission_mode": "default",
            });
            assert_eq!(state(&input), Some(expected), "{event}");
        }
    }

    #[test]
    fn a_subagents_stop_never_ends_the_sessions_turn() {
        let input = json!({
            "hook_event_name": "SubagentStop",
            "turn_id": "t1",
            "agent_id": "a1",
            "agent_type": "explorer",
            "stop_hook_active": false,
        });
        assert_eq!(state(&input), None);
        let stop = json!({"hook_event_name": "Stop", "agent_id": "a1"});
        assert_eq!(state(&stop), None);
    }

    #[test]
    fn other_codex_events_and_input_that_isnt_one_change_nothing() {
        for event in [
            "SessionStart",
            "SessionEnd",
            "SubagentStart",
            "PreCompact",
            "PostCompact",
            "PreModelRequest",
            "PostModelRequest",
            "SomeEventNotYetInvented",
        ] {
            assert_eq!(state(&json!({"hook_event_name": event})), None, "{event}");
        }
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

    /// The `hooks` table the `-c` arguments set, as Codex reads them: each is a flag, then
    /// a dotted key and its value, one line of TOML. Codex merges them into one table.
    fn hooks() -> toml::Table {
        let arguments = launch_arguments();
        assert_eq!(arguments.len() % 2, 0, "{arguments:?}");
        let mut lines = Vec::new();
        for pair in arguments.chunks(2) {
            assert_eq!(pair[0], "-c", "{arguments:?}");
            let (key, value) = pair[1].split_once('=').unwrap();
            assert!(key.starts_with("hooks."), "{key}");
            lines.push(format!("{key} = {value}"));
        }
        let parsed: toml::Table = toml::from_str(&lines.join("\n")).unwrap();
        parsed["hooks"].as_table().unwrap().clone()
    }

    /// The command of the hook for `event`.
    fn command_of(hooks: &toml::Table, event: &str) -> String {
        hooks[event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn the_arguments_add_one_command_hook_for_each_event_that_reports_something() {
        let hooks = hooks();

        let mut events: Vec<&str> = hooks.keys().map(String::as_str).collect();
        events.sort_unstable();
        assert_eq!(
            events,
            [
                "Interrupt",
                "PermissionRequest",
                "PostToolUse",
                "PreToolUse",
                "SessionStart",
                "Stop",
                "UserPromptSubmit",
            ]
        );
        for (event, groups) in &hooks {
            let groups = groups.as_array().unwrap();
            assert_eq!(groups.len(), 1, "{event}");
            let group = groups[0].as_table().unwrap();
            assert!(!group.contains_key("matcher"), "{event}: {group:?}");
            let handlers = group["hooks"].as_array().unwrap();
            assert_eq!(handlers.len(), 1, "{event}");
            let hook = handlers[0].as_table().unwrap();
            assert_eq!(hook["type"].as_str(), Some("command"), "{event}");
            assert!(!hook.contains_key("async"), "{event}: {hook:?}");
            // Codex caps an `Interrupt` hook's timeout at 3 seconds.
            let timeout = hook["timeout"].as_integer().unwrap();
            assert!((1..=3).contains(&timeout), "{event}: timeout {timeout}");
        }
    }

    #[test]
    fn every_event_runs_the_same_command_at_every_launch() {
        let hooks = hooks();
        let command = command_of(&hooks, "SessionStart");

        for event in hooks.keys() {
            assert_eq!(command_of(&hooks, event), command, "{event}");
        }
        assert_eq!(launch_arguments(), launch_arguments());
    }

    #[test]
    fn the_command_reads_the_url_and_token_from_the_environment_and_never_fails() {
        let command = command_of(&hooks(), "SessionStart");

        // Codex runs it with the user's login shell, which may not be a POSIX one.
        let script = command
            .strip_prefix("sh -c '")
            .and_then(|rest| rest.strip_suffix('\''))
            .unwrap_or_else(|| panic!("not one sh -c script: {command}"));
        assert!(!script.contains('\''), "{script}");
        assert!(
            script.contains(&format!(
                "printf \"Authorization: Bearer %s\\n\" \"${TOKEN_VARIABLE}\" | curl "
            )),
            "the token goes through a builtin, never curl's arguments: {script}"
        );
        assert!(script.contains("--header @-"), "{script}");
        assert!(script.contains(&format!("\"${URL_VARIABLE}\"")), "{script}");
        assert!(script.ends_with("; exit 0"), "{script}");
    }

    /// Runs the hook's command with `sh` as Codex does, `input` on its stdin, the URL of a
    /// listener on loopback and `token` in its environment, and returns the request the
    /// listener read.
    fn run_hook(input: &str, token: &str) -> String {
        use std::io::{Read, Write};
        use std::process::{Command, Stdio};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/v1/sessions/shop/feat-x/agent/hook",
            listener.local_addr().unwrap()
        );
        let command = command_of(&hooks(), "SessionStart");
        let mut hook = Command::new("/bin/sh")
            .args(["-c", &command])
            .env(URL_VARIABLE, &url)
            .env(TOKEN_VARIABLE, token)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        hook.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        while !String::from_utf8_lossy(&request).contains(input) {
            let read = stream.read(&mut buffer).unwrap();
            assert_ne!(read, 0, "{}", String::from_utf8_lossy(&request));
            request.extend_from_slice(&buffer[..read]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
            .unwrap();
        assert!(hook.wait().unwrap().success());
        String::from_utf8(request).unwrap()
    }

    #[test]
    fn the_command_posts_its_input_to_the_hook_route_with_the_token() {
        let input = r#"{"hook_event_name":"SessionStart","session_id":"abc"}"#;

        let request = run_hook(input, "s3cret");

        assert!(
            request.starts_with("POST /v1/sessions/shop/feat-x/agent/hook HTTP/1.1\r\n"),
            "{request}"
        );
        let headers = request.to_lowercase();
        assert!(
            headers.contains("\r\nauthorization: bearer s3cret\r\n"),
            "{request}"
        );
        assert!(
            headers.contains("\r\ncontent-type: application/json\r\n"),
            "{request}"
        );
        assert!(request.ends_with(input), "{request}");
    }
}

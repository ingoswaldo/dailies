//! Codex's hooks (AG-7): the `-c` argument that makes the built-in Codex report the id of
//! each conversation it starts or resumes to the control endpoint, as Codex can't be given
//! one at launch.
//!
//! The hook is a `SessionStart` command hook, passed on the command line only: Dailies
//! never writes Codex's config or hooks files, and the user's own hooks keep working, as
//! Codex runs the hooks of each of its config layers, the command line's included. Its
//! command posts the hook's JSON input to the session's hook route, from [`URL_VARIABLE`],
//! with the launch's hook token from [`TOKEN_VARIABLE`] as a bearer token. Both come from
//! the agent's environment, so the token is in no process's arguments, and the command
//! never changes.
//!
//! Codex runs a hook only once the user trusted it: the first launch shows Codex's own
//! review of new hooks, and Codex saves the user's choice. As the command never changes,
//! that review comes once; changing the hook brings it back. A launch whose hook doesn't run
//! reports nothing, and the session resumes with Codex's picker.

use crate::hooks::{TOKEN_VARIABLE, URL_VARIABLE};

/// Seconds Codex waits for the hook. Short, so a host that is gone or slow never holds up
/// the agent; curl gives up a second sooner, so the hook itself never times out.
const TIMEOUT_SECONDS: u64 = 3;

/// The arguments that make Codex report its conversation to the URL in [`URL_VARIABLE`]:
/// `-c` and the hook, as a dotted key and its TOML value. Every launch gets the same ones.
pub fn launch_arguments() -> [String; 2] {
    // A JSON string is a TOML basic string: both escape `"` and `\` the same way.
    let command = serde_json::Value::from(command()).to_string();
    [
        "-c".to_owned(),
        format!(
            "hooks.SessionStart=[{{hooks=[{{type=\"command\",command={command},\
             timeout={TIMEOUT_SECONDS}}}]}}]"
        ),
    ]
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
    use super::*;

    /// The `hooks` table the `-c` argument sets, as Codex reads it: the dotted key and its
    /// value are one line of TOML.
    fn hooks() -> toml::Table {
        let [flag, setting] = launch_arguments();
        assert_eq!(flag, "-c");
        let (key, value) = setting.split_once('=').unwrap();
        assert_eq!(key, "hooks.SessionStart");
        let parsed: toml::Table = toml::from_str(&format!("{key} = {value}")).unwrap();
        parsed["hooks"].as_table().unwrap().clone()
    }

    #[test]
    fn the_argument_adds_one_session_start_command_hook_for_every_source() {
        let hooks = hooks();

        let groups = hooks["SessionStart"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        let group = groups[0].as_table().unwrap();
        assert!(!group.contains_key("matcher"), "{group:?}");
        let handlers = group["hooks"].as_array().unwrap();
        assert_eq!(handlers.len(), 1);
        let hook = handlers[0].as_table().unwrap();
        assert_eq!(hook["type"].as_str(), Some("command"));
        let timeout = hook["timeout"].as_integer().unwrap();
        assert!((1..=5).contains(&timeout), "timeout {timeout}");
    }

    #[test]
    fn the_command_reads_the_url_and_token_from_the_environment_and_never_fails() {
        let hooks = hooks();
        let command = hooks["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();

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
        let hooks = hooks();
        let command = hooks["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let mut hook = Command::new("/bin/sh")
            .args(["-c", command])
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

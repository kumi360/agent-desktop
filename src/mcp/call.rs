//! Runs one tool call as a child process of this same binary and maps its JSON envelope to an MCP result.

use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use super::calls::Calls;
use super::catalog::{Output, Tool};

const CANCELLED: &str = "Cancelled";

/// Runs `tool` with `arguments` for request `id`, carrying the server's own global flags, and returns a
/// `CallToolResult`. A cancelled call returns early; the caller sends no response for it.
pub(crate) fn call(
    tool: &Tool,
    arguments: &Map<String, Value>,
    globals: &[String],
    calls: &Calls,
    id: &Value,
    cues: Option<&Value>,
    activity: impl Fn(&str) + Send,
) -> Value {
    let argv = match tool.argv(arguments) {
        Ok(argv) => argv,
        Err(message) => return error_result(&message),
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return error_result(&format!("Cannot locate agent-desktop: {error}")),
    };
    let mut command = child_command(&exe, tool, argv, globals);
    if super::activity_events() {
        if let Some(cues) = cues.filter(|cues| cues.is_array()) {
            let cues = cues.to_string();
            if cues.len() < 64 * 1024 {
                command.env("AGENT_DESKTOP_CURRENT_CUES", cues);
            }
        }
    }
    let (stdout, stderr) = match calls.start(id, &mut command) {
        None => return error_result(CANCELLED),
        Some(Err(error)) => return error_result(&format!("Cannot run agent-desktop: {error}")),
        Some(Ok(pipes)) => pipes,
    };
    let (stdout, stderr) = std::thread::scope(|scope| {
        let stderr = scope.spawn(move || read_stderr(stderr, activity));
        (read_all(stdout), stderr.join().unwrap_or_default())
    });
    let Some(mut child) = calls.take(id) else {
        return error_result(CANCELLED);
    };
    let status = child.wait();
    let succeeded = status.as_ref().is_ok_and(|status| status.success());
    let status = status.map_or_else(|error| error.to_string(), |status| status.to_string());
    tool_result(tool, &stdout, &stderr, &status, succeeded)
}

/// Maps a child's output to a result by the kind of output its tool writes, never by what the bytes look like.
/// A passthrough tool hands back its child's own stdout, empty output included, with its exit status.
fn tool_result(tool: &Tool, stdout: &[u8], stderr: &[u8], status: &str, succeeded: bool) -> Value {
    match tool.output {
        Output::Passthrough => json!({
            "content": [{ "type": "text", "text": String::from_utf8_lossy(stdout) }],
            "isError": !succeeded,
        }),
        Output::Envelope => match serde_json::from_slice::<Value>(stdout) {
            Ok(envelope) => envelope_result(envelope),
            Err(_) => error_result(&format!(
                "agent-desktop {} exited with {status} and no JSON envelope: {}",
                tool.path.join(" "),
                String::from_utf8_lossy(stderr).trim()
            )),
        },
    }
}

/// Builds the child command that runs `tool`. Server globals precede an ordinary tool. `sandbox exec` gets
/// none: they describe this host, and the guest command carries its own flags after `--`.
fn child_command(exe: &Path, tool: &Tool, argv: Vec<String>, globals: &[String]) -> Command {
    let globals = match tool.path == ["sandbox", "exec"] {
        true => &[],
        false => globals,
    };
    let mut command = Command::new(exe);
    command
        .args(globals)
        .args(argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn read_stderr(pipe: Option<impl Read>, activity: impl Fn(&str)) -> Vec<u8> {
    let Some(pipe) = pipe else { return Vec::new() };
    let mut input = BufReader::new(pipe);
    let mut line = Vec::new();
    let mut diagnostics = Vec::new();
    while input
        .read_until(b'\n', &mut line)
        .is_ok_and(|bytes| bytes > 0)
    {
        if let Some(command) = line
            .strip_prefix(b"OPENBOT_DESKTOP_ACTIVE ")
            .and_then(|raw| std::str::from_utf8(raw).ok())
        {
            activity(command.trim_end());
        } else {
            diagnostics.extend_from_slice(&line);
        }
        line.clear();
    }
    diagnostics
}

fn read_all(pipe: Option<impl Read>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes);
    }
    bytes
}

/// Maps an envelope to a result: the envelope as structured content and text, an image block for inline screenshots.
pub(crate) fn envelope_result(mut envelope: Value) -> Value {
    let is_error = envelope["ok"] != Value::Bool(true);
    let image = take_inline_image(&mut envelope);
    let mut content = vec![json!({ "type": "text", "text": envelope.to_string() })];
    content.extend(image);
    json!({ "content": content, "structuredContent": envelope, "isError": is_error })
}

fn take_inline_image(envelope: &mut Value) -> Option<Value> {
    let data = envelope.get_mut("data")?.as_object_mut()?;
    let mime_type = match data.get("format")?.as_str()? {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };
    if !data.get("data").is_some_and(Value::is_string) {
        return None;
    }
    let Value::String(encoded) = data.remove("data")? else {
        return None;
    };
    Some(json!({ "type": "image", "data": encoded, "mimeType": mime_type }))
}

pub(super) fn activity_params(id: &Value, cue: &Value) -> Value {
    let mut params = json!({
        "requestId": id,
        "command": cue["command"],
        "index": cue["index"],
        "ending": cue["ending"],
        "confirmed": cue["confirmed"],
    });
    if cue.get("overlayUnavailable").and_then(Value::as_bool) == Some(true) {
        params["overlayUnavailable"] = json!(true);
    }
    if cue.get("finished").and_then(Value::as_bool) == Some(true) {
        params["finished"] = json!(true);
    }
    params
}

#[cfg(test)]
mod activity_param_tests {
    use super::*;

    #[test]
    fn overlay_failure_and_step_completion_reach_the_host() {
        let started = activity_params(
            &json!(7),
            &json!({
                "command": "move-window",
                "index": 2,
                "confirmed": true,
                "overlayUnavailable": true
            }),
        );
        assert_eq!(started["requestId"], 7);
        assert_eq!(started["command"], "move-window");
        assert_eq!(started["confirmed"], true);
        assert_eq!(started["overlayUnavailable"], true);
        assert_ne!(started["finished"], true);

        let done = activity_params(
            &json!(7),
            &json!({ "command": "snapshot", "index": 0, "finished": true }),
        );
        assert_eq!(done["finished"], true);
        assert_eq!(done["command"], "snapshot");
        assert_eq!(done["index"], 0);
    }
}

fn error_result(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run_cli(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .args(args)
        .env("AGENT_DESKTOP_HOME", "relative/no-desktop")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("CLI starts");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(input)
        .expect("stdin accepts input");
    child.wait_with_output().expect("CLI exits")
}

#[test]
fn each_stdin_command_rejects_invalid_utf8_before_dispatch() {
    let input = b"private-marker\xff";
    for args in [
        vec!["type", "@s8f3k2p9:e1", "--stdin"],
        vec!["set-value", "@s8f3k2p9:e1", "--stdin"],
        vec!["clipboard-set", "--stdin"],
    ] {
        let output = run_cli(&args, input);
        let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!output.status.success());
        assert_eq!(response["command"], args[0]);
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "INVALID_ARGS");
        assert!(
            response["error"]["message"]
                .as_str()
                .unwrap()
                .contains("valid UTF-8")
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private-marker"));
    }
}

#[test]
fn click_stdin_rejects_partial_or_extra_input_before_dispatch() {
    for input in [
        b"".as_slice(),
        b"@e1\n",
        b"@s8f3k2p9:e1",
        b"@s8f3k2p9:e1\n@private-marker:e2\n",
        b"private-marker\xff\n",
        &[b'x'; 257],
    ] {
        let output = run_cli(&["click", "-"], input);
        let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!output.status.success());
        assert_eq!(response["command"], "click");
        assert_eq!(response["error"]["code"], "INVALID_ARGS");
        assert_eq!(
            response["error"]["disposition"]["delivery"],
            "not_delivered"
        );
        assert_eq!(response["error"]["disposition"]["retry"], "safe");
        assert!(
            !response["error"]["message"]
                .as_str()
                .unwrap()
                .contains("AGENT_DESKTOP_HOME")
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private-marker"));
    }
}

#[test]
fn click_stdin_reaches_the_same_state_root_check_as_an_argument() {
    let direct = run_cli(&["click", "@s8f3k2p9:e1"], b"");
    let error: serde_json::Value = serde_json::from_slice(&direct.stdout).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("AGENT_DESKTOP_HOME")
    );
    for line in [b"@s8f3k2p9:e1\n".as_slice(), b"@s8f3k2p9:e1\r\n"] {
        let piped = run_cli(&["click", "-"], line);
        assert_eq!(piped.status.code(), direct.status.code());
        assert_eq!(piped.stdout, direct.stdout);
    }
}

mod stream {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    struct Session {
        root: PathBuf,
        id: String,
    }

    impl Session {
        fn new(label: &str, traced: bool) -> Self {
            let path = std::env::temp_dir().join(format!(
                "agent-desktop-stream-{label}-{}",
                std::process::id()
            ));
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new()
                    .mode(0o700)
                    .create(&path)
                    .unwrap();
            }
            #[cfg(not(unix))]
            std::fs::create_dir(&path).unwrap();
            let mut session = Self {
                root: path,
                id: String::new(),
            };
            let mut start = session.cli();
            start.args(["session", "start", "--no-cursor"]);
            if !traced {
                start.arg("--no-trace");
            }
            let out = start.output().unwrap();
            assert!(out.status.success());
            let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
            session.id = answer["data"]["session_id"].as_str().unwrap().to_owned();
            session
        }

        fn cli(&self) -> Command {
            let mut command = Command::new(env!("CARGO_BIN_EXE_agent-desktop"));
            command
                .env("AGENT_DESKTOP_HOME", &self.root)
                .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
                .env_remove("AGENT_DESKTOP_SESSION")
                .env_remove("AGENT_DESKTOP_AGENT_ID");
            command
        }

        fn pipe(&self) -> Command {
            let mut command = self.cli();
            command.args(["--session", &self.id, "batch", "-"]);
            command
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn invalid(cmd: &mut Command, input: &[u8]) {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(!out.status.success());
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["command"], "batch", "{answer}");
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["error"]["code"], "INVALID_ARGS");
        assert_eq!(answer["error"]["disposition"]["delivery"], "not_delivered");
        for data in [&out.stdout, &out.stderr] {
            assert!(!String::from_utf8_lossy(data).contains("private-marker"));
        }
    }

    #[test]
    fn empty_pipe_exits_successfully_without_an_envelope() {
        let session = Session::new("empty", false);
        let mut child = session
            .pipe()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdin.take());
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        assert!(out.stdout.is_empty());
    }

    #[test]
    fn the_first_command_error_ends_the_stream_with_one_redacted_reply() {
        let session = Session::new("missing", false);
        let mut child = session
            .pipe()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(
            b"{\"command\":\"type\",\"args\":{\"ref_id\":\"@s8f3k2p9:e1\",\"text\":\"private-marker\"}}\n{}\n"
        ).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.ends_with(b"\n"));
        assert_eq!(out.stdout.iter().filter(|&&byte| byte == b'\n').count(), 1);
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["command"], "type");
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "SNAPSHOT_NOT_FOUND");
        assert_eq!(reply["error"]["disposition"]["delivery"], "not_delivered");
        for stream in [&out.stdout, &out.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains("private-marker"));
        }
    }

    #[test]
    fn only_complete_single_action_frames_reach_dispatch() {
        let session = Session::new("frames", false);
        for input in [
            b"\n".as_slice(),
            b"\xff\n",
            b"{}\n{}\n",
            br#"{"command":"click","args":{"ref_id":"@s8f3k2p9:e1"}}"#,
            b"{\"command\":\"version\",\"args\":{}}\n",
            b"{\"command\":\"click\",\"args\":[\"@s8f3k2p9:e1\"]}\n",
            b"{\"command\":\"type\",\"args\":{\"ref_id\":\"@s8f3k2p9:e1\",\"text\":\"private-marker\",\"stdin\":true}}\n",
            b"{\"command\":\"type\",\"args\":{\"ref_id\":\"@s8f3k2p9:e1\",\"text\":\"private-marker\\u0000\"}}\n",
            b"{\"command\":\"click\",\"session\":\"private-marker\",\"args\":{\"ref_id\":\"@s8f3k2p9:e1\"}}\n",
        ] {
            invalid(&mut session.pipe(), input);
        }
    }

    #[test]
    fn snapshots_require_one_explicit_app_and_window_without_a_root_override() {
        use serde_json::json;

        let session = Session::new("snapshot", false);
        let app = "invalid.private-marker";
        let id = "w-4294967295";
        for args in [
            json!({"app":app}),
            json!({"window_id":id}),
            json!({"app":null,"window_id":id}),
            json!({"app":"  ","window_id":id}),
            json!({"app":app,"window_id":"  "}),
            json!({"app":app,"window_id":id,"surface":"sheet"}),
            json!({"app":app,"window_id":id,"surface":"menubar"}),
            json!({"app":app,"window_id":id,"root":"@s8f3k2p9:e1"}),
            json!({"app":app,"window_id":id,"force_electron_a11y":true}),
        ] {
            let frame = json!({"command":"snapshot","args":args});
            invalid(&mut session.pipe(), format!("{frame}\n").as_bytes());
        }
    }

    #[test]
    fn requires_an_explicit_active_untraced_headless_session() {
        let session = Session::new("scope", false);
        invalid(
            session
                .cli()
                .env("AGENT_DESKTOP_SESSION", &session.id)
                .args(["batch", "-"]),
            b"",
        );
        invalid(session.pipe().env_remove("AGENT_DESKTOP_POLICY_LOCK"), b"");
        invalid(session.pipe().arg("--headed"), b"");
        invalid(session.pipe().arg("--trace-strict"), b"");
        invalid(&mut Session::new("trace", true).pipe(), b"");
        assert!(
            session
                .cli()
                .args(["session", "end", &session.id])
                .output()
                .unwrap()
                .status
                .success()
        );
        invalid(&mut session.pipe(), b"");
    }

    #[test]
    fn an_idle_partial_frame_expires_without_waiting_for_eof() {
        let session = Session::new("timeout", false);
        let mut child = session
            .pipe()
            .args(["--timeout-ms", "150"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(br#"{"command":"click""#).unwrap();
        let start = std::time::Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed().as_secs() >= 5 {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the stream must close even if the caller never sends LF");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let out = child.wait_with_output().unwrap();
        drop(input);
        assert!(!out.status.success());
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["command"], "batch");
        assert_eq!(answer["error"]["code"], "TIMEOUT");
        assert_eq!(answer["error"]["disposition"]["delivery"], "not_delivered");
    }

    #[test]
    fn the_line_limit_includes_the_terminating_newline() {
        let session = Session::new("limit", false);
        let mut line = br#"{"command":"click","args":{"ref_id":"@s8f3k2p9:e1"}}"#.to_vec();
        line.resize(1024 * 1024, b' ');
        line.push(b'\n');
        invalid(&mut session.pipe(), &line);
    }
}

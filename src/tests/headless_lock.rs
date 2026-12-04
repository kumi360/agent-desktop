use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

#[test]
fn locked_commands_fail_before_permissions_or_resolution() {
    for args in [
        vec!["--headed", "version"],
        vec!["press", "cmd+c"],
        vec!["press", "return"],
        vec!["press", "shift+return"],
        vec!["press", "cmd+return", "--app", "TextEdit"],
        vec!["--headed", "press", "return", "--app", "TextEdit"],
        vec!["focus", "@s1:e1"],
        vec!["focus-window", "--window-id", "w-1"],
        vec!["double-click", "@s1:e1"],
        vec!["triple-click", "@s1:e1"],
        vec!["hover", "@s1:e1"],
        vec!["drag", "--from-xy", "1,1", "--to-xy", "2,2"],
        vec!["mouse-move", "--xy", "1,1"],
        vec!["mouse-click", "--xy", "1,1"],
        vec!["mouse-down", "--xy", "1,1"],
        vec!["mouse-up", "--xy", "1,1"],
        vec!["mouse-wheel", "--x", "1", "--y", "1", "--dy=-3"],
        vec!["key-down", "a"],
        vec!["key-up", "a"],
        vec!["launch", "Safari", "--activate"],
        vec!["permissions", "--guide"],
        vec!["permissions", "--request"],
        vec!["session", "start", "--no-cursor"],
        vec!["cursor-overlay", "disable"],
        vec![
            "cursor-overlay",
            "enable",
            "--style",
            "orb",
            "--accent",
            "#9B5CFF",
        ],
        vec!["cursor-overlay", "enable", "--accent", "#9B5CFF"],
        vec!["sandbox", "start", "demo", "--window"],
        vec!["sandbox", "list"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
            .args(&args)
            .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
            .env("AGENT_DESKTOP_CURSOR", "off")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("POLICY_DENIED"),
            "{args:?}: {text} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn locked_batch_rejects_smuggled_bypass_commands() {
    for batch_json in [
        r#"[{"command":"press","args":{"combo":"cmd+c"}}]"#,
        r#"[{"command":"press","args":{"combo":"return"}}]"#,
        r#"[{"command":"launch","args":{"app":"Safari","activate":true}}]"#,
        r#"[{"command":"permissions","args":{"guide":true}}]"#,
        r#"[{"command":"permissions","args":{"request":true}}]"#,
        r#"[{"command":"session","args":{"action":"start","no_cursor":true}}]"#,
        r#"[{"command":"cursor-overlay","args":{"action":"disable"}}]"#,
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
            .args(["batch", batch_json])
            .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
            .env("AGENT_DESKTOP_CURSOR", "off")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            !out.status.success(),
            "batch should fail under headless lock: {batch_json} => {text}"
        );
        assert!(
            text.contains("POLICY_DENIED") || text.contains("INVALID_ARGS"),
            "unexpected batch response for {batch_json}: {text}"
        );
    }
}

#[test]
fn locked_mcp_catalog_omits_physical_and_cursor_hide_tools() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .arg("mcp")
        .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let j: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let names: Vec<_> = j["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"desktop_press"),
        "headless lock must keep targeted return available, got {names:?}"
    );
    for n in [
        "focus",
        "focus_window",
        "double_click",
        "triple_click",
        "hover",
        "drag",
        "mouse_move",
        "mouse_click",
        "mouse_down",
        "mouse_up",
        "mouse_wheel",
        "key_down",
        "key_up",
        "cursor_overlay_disable",
        "sandbox_start",
        "sandbox_exec",
    ] {
        assert!(!names.contains(&format!("desktop_{n}").as_str()), "{n}");
    }
}

#[test]
fn mcp_session_bootstraps_enabled_cursor_manifest_and_exits_within_2s_with_inflight_wait() {
    let state_root = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("ad-mcp-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&state_root);
    std::fs::create_dir_all(&state_root).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .args(["--session", "sess-openbot-082", "--agent-id", "kite", "mcp"])
        .env("AGENT_DESKTOP_HOME", &state_root)
        .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
        .env("AGENT_DESKTOP_AGENT_NAME", "Kite")
        .env("AGENT_DESKTOP_CURSOR", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = std::io::BufReader::new(stdout);
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n")
        .unwrap();
    stdin.flush().unwrap();
    let mut init_line = String::new();
    std::io::BufRead::read_line(&mut reader, &mut init_line).unwrap();
    assert!(
        init_line.contains("\"id\":1"),
        "unexpected init: {init_line}"
    );

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"desktop_wait\",\"arguments\":{\"ms\":30000}}}\n")
        .unwrap();
    stdin.flush().unwrap();
    drop(stdin);

    let started = Instant::now();
    let status = child.wait().unwrap();
    let elapsed = started.elapsed();
    assert!(
        elapsed.as_millis() <= 2_000,
        "mcp with in-flight 30s wait must exit <= 2s on EOF, took {}ms",
        elapsed.as_millis()
    );
    assert!(status.success(), "clean EOF exit expected");

    let manifest_path = state_root
        .join("sessions")
        .join("sess-openbot-082")
        .join("session.json");
    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .expect("mcp --session must bootstrap session.json for cursor overlay");
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["cursor_overlay"]["enabled"], true);
    assert_eq!(manifest["cursor_overlay"]["multi_agent"], true);
    assert!(
        manifest["ended_at"].is_number(),
        "clean exit marks ended_at"
    );

    let _ = std::fs::remove_dir_all(&state_root);
}

#[test]
fn locked_return_to_a_missing_app_is_not_a_policy_denial() {
    let out = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .args(["press", "return", "--app", "KiteMissingTextKeyApp"])
        .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
        .env("AGENT_DESKTOP_CURSOR", "off")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    assert!(
        !text.contains("POLICY_DENIED"),
        "targeted return must pass the lock: {text}"
    );
}

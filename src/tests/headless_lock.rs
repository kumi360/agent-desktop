use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn locked_commands_fail_before_permissions_or_resolution() {
    for args in [
        vec!["--headed", "version"],
        vec!["press", "cmd+c"],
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
fn locked_mcp_catalog_omits_physical_tools() {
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
    for n in [
        "press",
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
    ] {
        assert!(!names.contains(&format!("desktop_{n}").as_str()), "{n}");
    }
}

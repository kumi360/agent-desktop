use std::process::{Command, Stdio};
use std::time::Instant;

#[cfg(target_os = "macos")]
#[test]
fn background_text_field_receives_return_and_shift_return() {
    let root = std::env::temp_dir().join(format!("kite-text-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("field.swift");
    let binary = root.join("KiteTextKeyField");
    let log_path = root.join("keys.log");
    std::fs::write(&source, FIELD_SWIFT).unwrap();
    let compiled = Command::new("/usr/bin/swiftc")
        .args(["-O", "-o"])
        .arg(&binary)
        .arg(&source)
        .output()
        .expect("swiftc");
    assert!(
        compiled.status.success(),
        "swiftc failed: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let mut child = Command::new(&binary)
        .arg(&log_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let _kill = KillOnDrop(child);
    let mut ready = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut ready).unwrap();
    let pid: u32 = ready
        .trim()
        .strip_prefix("READY ")
        .unwrap_or("")
        .parse()
        .unwrap_or_else(|_| panic!("helper did not report a pid: {ready}"));
    let started = wait_log(&log_path, "ACTIVE ");
    assert!(
        started.contains("ACTIVE false"),
        "helper took focus while starting: {started}"
    );
    let name = app_name_for_pid(pid);
    assert!(
        !name.eq_ignore_ascii_case("OpenBot"),
        "refusing to press keys into OpenBot"
    );

    let bare = press(&name, "return");
    let after_return = wait_log(&log_path, "VALUE ");
    assert!(
        after_return.contains("RETURN") && !after_return.contains("SHIFT-RETURN"),
        "return was not delivered: command {bare} log {after_return}"
    );
    assert!(
        after_return.lines().any(|line| line == "VALUE "),
        "return must not insert a newline: {after_return}"
    );

    let shifted = press(&name, "shift+return");
    let after_shift = wait_log(&log_path, "VALUE \\n");
    assert!(
        after_shift.contains("SHIFT-RETURN"),
        "shift-return was not delivered: command {shifted} log {after_shift}"
    );
    assert!(
        after_shift.lines().any(|line| line == "VALUE \\n"),
        "shift-return must insert one newline: {after_shift}"
    );
    let ended = std::fs::read_to_string(&log_path).unwrap_or_default();
    assert!(
        !ended.lines().any(|line| line == "ACTIVE true"),
        "helper became active: {ended}"
    );
    let front_after = front_pid();
    assert!(
        !front_mentions_pid(&front_after, pid),
        "helper became frontmost: {front_after}"
    );
    drop(_kill);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(target_os = "macos")]
const FIELD_SWIFT: &str = r#"
import Cocoa

let logPath = CommandLine.arguments[1]
func write(_ line: String) {
    let url = URL(fileURLWithPath: logPath)
    if !FileManager.default.fileExists(atPath: logPath) {
        FileManager.default.createFile(atPath: logPath, contents: nil)
    }
    if let handle = try? FileHandle(forWritingTo: url) {
        defer { try? handle.close() }
        handle.seekToEndOfFile()
        if let data = (line + "\n").data(using: .utf8) {
            handle.write(data)
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let field = NSTextView(frame: NSRect(x: 0, y: 0, width: 180, height: 40))
field.isEditable = true
field.isSelectable = true
field.string = ""
let window = NSWindow(
    contentRect: NSRect(x: -4000, y: -4000, width: 200, height: 60),
    styleMask: [.borderless],
    backing: .buffered,
    defer: false
)
window.isReleasedWhenClosed = false
window.ignoresMouseEvents = true
window.collectionBehavior = [.stationary, .ignoresCycle]
window.contentView = field
window.orderBack(nil)
window.makeFirstResponder(field)
NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
    guard event.keyCode == 36 else { return event }
    if event.modifierFlags.contains(.shift) {
        field.string += "\n"
        write("SHIFT-RETURN")
    } else {
        write("RETURN")
    }
    write("VALUE \(field.string.replacingOccurrences(of: "\n", with: "\\n"))")
    write("ACTIVE \(NSApp.isActive)")
    return nil
}
let pid = ProcessInfo.processInfo.processIdentifier
write("READY \(pid)")
write("ACTIVE \(app.isActive)")
FileHandle.standardOutput.write("READY \(pid)\n".data(using: .utf8)!)
app.run()
"#;

#[cfg(target_os = "macos")]
struct KillOnDrop(std::process::Child);

#[cfg(target_os = "macos")]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(target_os = "macos")]
fn wait_log(path: &std::path::Path, needle: &str) -> String {
    let started = Instant::now();
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if text.contains(needle) || started.elapsed().as_secs() >= 8 {
            return text;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

#[cfg(target_os = "macos")]
fn front_mentions_pid(front: &str, pid: u32) -> bool {
    front
        .split(|c: char| !c.is_ascii_digit())
        .any(|token| token == pid.to_string())
}

fn front_pid() -> String {
    let front = Command::new("/usr/bin/lsappinfo")
        .arg("front")
        .output()
        .expect("lsappinfo front");
    let asn = String::from_utf8_lossy(&front.stdout);
    let asn = asn.lines().next().unwrap_or("").trim();
    let info = Command::new("/usr/bin/lsappinfo")
        .args(["info", "-only", "pid", asn])
        .output()
        .expect("lsappinfo pid");
    String::from_utf8_lossy(&info.stdout).trim().to_string()
}

#[cfg(target_os = "macos")]
fn app_name_for_pid(pid: u32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .args(["list-apps"])
        .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
        .env("AGENT_DESKTOP_CURSOR", "off")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let value: serde_json::Value = serde_json::from_str(text.trim())
        .unwrap_or_else(|_| panic!("list-apps was not JSON: {text}"));
    find_name(&value, pid).unwrap_or_else(|| panic!("pid {pid} missing from list-apps: {text}"))
}

#[cfg(target_os = "macos")]
fn find_name(value: &serde_json::Value, pid: u32) -> Option<String> {
    match value {
        serde_json::Value::Array(items) => items.iter().find_map(|item| find_name(item, pid)),
        serde_json::Value::Object(map) => {
            let matches =
                map.get("pid").and_then(serde_json::Value::as_u64) == Some(u64::from(pid));
            if matches {
                if let Some(name) = map.get("name").and_then(serde_json::Value::as_str) {
                    return Some(name.to_string());
                }
            }
            map.values().find_map(|child| find_name(child, pid))
        }
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn press(app: &str, combo: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_agent-desktop"))
        .args(["press", combo, "--app", app])
        .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
        .env("AGENT_DESKTOP_CURSOR", "off")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "press {combo} --app {app} failed: {text} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    text
}

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::sync::Mutex;

use super::MAX_MESSAGE_BYTES;

pub(super) fn read_message(input: &mut impl BufRead) -> Option<Result<Vec<u8>, RpcError>> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let limit = u64::try_from(MAX_MESSAGE_BYTES).unwrap_or(u64::MAX) + 1;
        let read = std::io::Read::take(&mut *input, limit)
            .read_until(b'\n', &mut line)
            .ok()?;
        if read == 0 {
            return None;
        }
        if line.len() > MAX_MESSAGE_BYTES && line.last() != Some(&b'\n') {
            input.skip_until(b'\n').ok()?;
            return Some(Err(RpcError::new(
                -32600,
                format!("Invalid Request: message exceeds {MAX_MESSAGE_BYTES} bytes"),
            )));
        }
        if !line.trim_ascii().is_empty() {
            return Some(Ok(line));
        }
    }
}

pub(super) fn write_line(out: &Mutex<std::io::Stdout>, message: &Value) {
    let Ok(mut out) = out.lock() else { return };
    let mut line = message.to_string();
    line.push('\n');
    if out
        .write_all(line.as_bytes())
        .and_then(|()| out.flush())
        .is_err()
    {
        eprintln!("agent-desktop mcp: failed to write to stdout");
    }
}

pub(super) struct RpcError {
    pub(super) code: i64,
    message: String,
    pub(super) data: Option<Value>,
}

impl RpcError {
    pub(super) fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub(super) fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub(super) fn response(&self, id: Value) -> Value {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        json!({ "jsonrpc": "2.0", "id": id, "error": error })
    }
}

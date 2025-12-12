use assert_cmd::prelude::*;
use gitai_mcp::Request;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// 通过 stdio 驱动 CLI mcp，验证 initialize -> tools/list -> tools/call echo 流程。
#[test]
fn mcp_stdio_roundtrip() {
    let mut cmd = Command::cargo_bin("gitai-cli").expect("binary built");
    cmd.arg("mcp");
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped());

    let mut child = cmd.spawn().expect("failed to spawn mcp");
    let mut stdin = child.stdin.take().expect("stdin available");
    let stdout = child.stdout.take().expect("stdout available");
    let mut reader = BufReader::new(stdout);

    // 1) initialize
    let init_request = Request::new(1, "initialize").with_params(json!({
        "protocolVersion": "2024-11-05",
        "clientInfo": { "name": "it-test", "version": "0.0.1" }
    }));
    write_message(&mut stdin, &init_request).expect("write init");
    let init_resp: serde_json::Value = read_message(&mut reader).expect("read init response");
    assert_eq!(init_resp["id"], 1);
    assert!(init_resp["result"].get("protocolVersion").is_some());

    // 2) list tools
    let list_request = Request::new(2, "tools/list");
    write_message(&mut stdin, &list_request).unwrap();
    let list_resp: serde_json::Value = read_message(&mut reader).unwrap();
    assert_eq!(list_resp["id"], 2);
    assert!(list_resp["result"]["tools"].as_array().is_some());

    // 3) call echo
    let call_request = Request::new(3, "tools/call").with_params(json!({
        "name": "echo",
        "arguments": { "message": "hello-cli" }
    }));
    write_message(&mut stdin, &call_request).unwrap();
    let call_resp: serde_json::Value = read_message(&mut reader).unwrap();
    assert_eq!(call_resp["id"], 3);
    let content = &call_resp["result"]["content"][0]["text"];
    assert_eq!(content, "hello-cli");

    // 关闭子进程
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
}

fn write_message<T: serde::Serialize>(stdin: &mut impl Write, msg: &T) -> std::io::Result<()> {
    let line = serde_json::to_string(msg).unwrap();
    stdin.write_all(line.as_bytes())?;
    stdin.write_all(b"\n")?;
    stdin.flush()
}

fn read_message<T: serde::de::DeserializeOwned>(
    reader: &mut impl BufRead,
) -> std::io::Result<T> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let val = serde_json::from_str(&line).unwrap();
    Ok(val)
}

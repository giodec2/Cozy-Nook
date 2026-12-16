//! Exercise the packaged command with a private XDG profile and no display.
#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

#[test]
fn stdio_discovery_and_abrupt_disconnect_preserve_the_last_acknowledged_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cozy-nook"))
        .arg("--mcp-headless")
        .env("XDG_DATA_HOME", dir.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut input = child.stdin.take().unwrap();
    let mut rpc = |id: u64, method: &str, mut params: Value| {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientInfo":{"name":"smoke","version":"1"},
            "io.modelcontextprotocol/clientCapabilities":{}
        });
        let message = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        writeln!(input, "{message}").unwrap();
        let reply: Value =
            serde_json::from_str(&rx.recv_timeout(Duration::from_secs(30)).unwrap()).unwrap();
        assert_eq!(reply["id"], id);
        assert!(
            reply.get("error").is_none() && reply["result"]["isError"] != true,
            "{reply}"
        );
        reply["result"].clone()
    };
    let info = rpc(1, "server/discover", json!({}));
    assert_eq!(
        info["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "cozy-nook"
    );
    let list = rpc(2, "tools/list", json!({}));
    let tools = list["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "apply_edits" && t["inputSchema"]["type"] == "object")
    );
    rpc(
        3,
        "tools/call",
        json!({"name":"new_project","arguments":{"name":"Reconnect"}}),
    );
    let result = rpc(
        4,
        "tools/call",
        json!({"name":"apply_edits","arguments":{"operations":[
            {"op":"add_room","a":[0,0],"b":[4,3],"name":"Office"},
            {"op":"place","asset":"desk","position":[2,1.5]}
        ]}}),
    );
    assert_eq!(result["structuredContent"]["applied"], true);
    child.kill().unwrap();
    child.wait().unwrap();
    let recovery = dir.path().join("cozy-nook/recovery");
    let drafts = std::fs::read_dir(recovery)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(drafts.len(), 1);
    let doc: Value = serde_json::from_slice(&std::fs::read(drafts[0].path()).unwrap()).unwrap();
    assert_eq!(doc["project"]["name"], "Reconnect");
    assert_eq!(doc["project"]["furniture"][0]["asset"], "desk");
}

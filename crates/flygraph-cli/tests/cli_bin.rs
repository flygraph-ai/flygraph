use std::process::Command;

fn flygraph_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flygraph")
}

#[test]
fn version_flag_writes_json() {
    let output = match Command::new(flygraph_bin()).arg("--version").output() {
        Ok(output) => output,
        Err(_) => panic!("spawn"),
    };
    assert_eq!(output.status.code(), Some(0));
    let stdout = match String::from_utf8(output.stdout) {
        Ok(text) => text,
        Err(_) => panic!("utf8"),
    };
    if !stdout.contains("\"ok\":true") {
        panic!("version {stdout}");
    }
    if !stdout.contains("flygraph") {
        panic!("name {stdout}");
    }
    if !stdout.contains("\"version\":\"2.0.1\"") {
        panic!("version {stdout}");
    }
}

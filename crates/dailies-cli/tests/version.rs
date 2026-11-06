use std::process::Command;

#[test]
fn version_flag_prints_the_binary_name_and_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_dailies"))
        .arg("--version")
        .output()
        .expect("the dailies binary should run");

    assert!(output.status.success(), "exit status: {}", output.status);
    // The version is the workspace's `version` in Cargo.toml.
    let expected = format!("dailies {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

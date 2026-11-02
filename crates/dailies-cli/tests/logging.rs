use std::process::Command;

#[test]
fn an_invalid_rust_log_directive_does_not_stop_the_binary() {
    let output = Command::new(env!("CARGO_BIN_EXE_dailies"))
        .env("RUST_LOG", "info,dailies=loud")
        .output()
        .expect("the dailies binary should run");

    assert!(
        output.status.success(),
        "{}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

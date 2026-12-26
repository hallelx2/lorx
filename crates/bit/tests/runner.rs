//! `bit runner install` and `bit runner unregister` are wired through to the runner.

use std::process::Command;

fn bit(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_bit"))
        .args(args)
        .env("BIT_NO_UPDATE_CHECK", "1")
        .output()
        .unwrap()
}

#[test]
fn runner_install_and_unregister_are_in_help() {
    let help = bit(&["runner", "--help"]);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("install"), "{text}");
    assert!(text.contains("unregister"), "{text}");

    let install = bit(&["runner", "install", "--help"]);
    assert!(install.status.success());
    let text = String::from_utf8_lossy(&install.stdout);
    assert!(text.contains("--token"), "{text}");
    assert!(text.contains("--server"), "{text}");
    assert!(text.contains("--service"), "{text}");
    assert!(text.contains("--labels"), "{text}");

    let un = bit(&["runner", "unregister", "--help"]);
    assert!(un.status.success());
}

#[test]
fn runner_unregister_without_a_registration_succeeds() {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bit"))
        .args(["runner", "unregister"])
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"))
        .env("LORX_RUNNER_CONFIG", home.path().join("runner.json"))
        .env("LORX_RUNNER_DATA", home.path().join("data"))
        .env("LORX_RUNNER_SERVICE_SKIP_START", "1")
        .env("BIT_NO_UPDATE_CHECK", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("was not registered"), "{text}");
}

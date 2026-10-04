pub fn self_test(dir: &str) {
    std::process::Command::new("git").args(["-c"]).arg(format!("core.hooksPath={}", dir)).status().unwrap();
}

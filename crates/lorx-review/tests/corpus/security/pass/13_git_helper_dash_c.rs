pub fn self_test(repo: &Path, dir: &Path) {
    let _out = git::command(Some(repo))
        .args(["-c"])
        .arg(format!("core.hooksPath={}", dir.display()))
        .args(["hook", "run", "pre-receive"])
        .output();
}

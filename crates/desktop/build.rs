use std::process::Command;

fn main() {
    // For the details people send with a problem. Missing when it's built without git.
    let git = |args: &[&str]| {
        let output = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let commit = git(&["show", "-s", "--format=%h, %cs"]).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=STOMPBOX_COMMIT={commit}");
    if let Some(log) = git(&["rev-parse", "--path-format=absolute", "--git-path", "logs/HEAD"]).filter(|log| std::path::Path::new(log).exists()) {
        println!("cargo:rerun-if-changed={log}");
    }
    println!("cargo:rerun-if-env-changed=STOMPBOX_SITE");
    tauri_build::build();
}

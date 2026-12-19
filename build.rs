//! Stamps the build with its source state, so `--version`, the room header and
//! `!glad status` tell two builds of the same release apart.
use std::process::Command;

fn main() {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    // A packaged build has no checkout: its recipe sets GLADSHEIM_BUILD.
    let stamp = std::env::var("GLADSHEIM_BUILD")
        .ok()
        .or_else(|| {
            let hash = git(&["rev-parse", "--short=7", "HEAD"])?;
            // "+" marks a build from changes that are not committed.
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
                .is_some_and(|s| !s.is_empty());
            Some(format!("{hash}{}", if dirty { "+" } else { "" }))
        })
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=GLADSHEIM_BUILD={stamp}");
    println!("cargo:rerun-if-env-changed=GLADSHEIM_BUILD");
    for path in ["build.rs", "Cargo.toml", "src", "core"] {
        println!("cargo:rerun-if-changed={path}");
    }
    // A commit changes the index and HEAD without touching a source file.
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        println!("cargo:rerun-if-changed={dir}/index");
        println!("cargo:rerun-if-changed={dir}/HEAD");
    }
}

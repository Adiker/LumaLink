// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/index");
    println!("cargo:rerun-if-changed=.git/refs/heads");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=REVISION");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let archived = std::fs::read_to_string("REVISION")
        .ok()
        .map(|s| s.trim().to_owned());
    let status = if archived.is_some() {
        Some(String::new())
    } else {
        git(&["status", "--porcelain"])
    };
    let rev = archived
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let source = match (rev, status) {
        (Some(id), Some(status)) if status.is_empty() => {
            format!("https://github.com/Adiker/LumaLink/tree/{id}")
        }
        _ => "https://github.com/Adiker/LumaLink (wersja robocza)".into(),
    };
    println!("cargo:rustc-env=LUMALINK_SOURCE={source}");
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("ui/lang");
    slint_build::compile_with_config("ui/main.slint", config).expect("compile LumaLink UI");
}

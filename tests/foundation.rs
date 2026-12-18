// SPDX-License-Identifier: GPL-3.0-only

#[test]
fn executable_reports_package_version() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_lumalink"))
        .arg("--version")
        .output()
        .expect("could not start LumaLink");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("LumaLink {}", env!("CARGO_PKG_VERSION"))
    );
}

// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/main.slint", config).expect("compile LumaLink UI");
}

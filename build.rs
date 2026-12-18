// SPDX-License-Identifier: GPL-3.0-only

// Check the host-side Slint compiler dependency before the first UI is added.
use slint_build as _;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
}

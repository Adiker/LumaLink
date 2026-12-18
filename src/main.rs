// SPDX-License-Identifier: GPL-3.0-only

// Link the planned stack on both platforms without a window or a Bluetooth adapter.
use {
    btleplug as _, futures_util as _, serde as _, serde_json as _, slint as _, tokio as _,
    uuid as _,
};

fn main() {
    println!("LumaLink {}", env!("CARGO_PKG_VERSION"));
}

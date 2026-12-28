<p align="center">
  <img src="packaging/lumalink.svg" width="88" alt="">
</p>
<h1 align="center">LumaLink</h1>
<p align="center">
  <strong>English</strong> · <a href="README.pl.md">Polski</a>
</p>
<p align="center">
  <a href="https://github.com/Adiker/LumaLink/releases/latest">Download</a> ·
  <a href="#installation">Installation</a> ·
  <a href="#first-connection">First connection</a> ·
  <a href="docs/quickstart.en.md#troubleshooting">Troubleshooting</a> ·
  <a href="docs/README.md">Documentation</a>
</p>

Control Bluetooth Low Energy (BLE) LED strips from **Linux or Windows**.
Set a colour on one strip, adjust several lights together or save a scene
that gives each light its own settings.

**English and Polish** · Choose **English** from the **Polski** dropdown
next to the theme selector. The change is immediate and saved locally.
The language selector and OLED theme are available from version 0.2.0.

![LumaLink in English with the RGB colour picker and brightness controls](docs/images/lumalink-en.png)

## What you can do

- **Appearance** — follow the system theme or choose Light, Dark or [OLED with a pure black background](docs/images/lumalink-oled-en.png).
- **Colour and brightness** — pick a colour, enter a hex value like `#FF7020` or adjust brightness separately. Compatible controllers also offer white and colour temperature controls.
- **Live send** — use the mouse wheel over a slider or dropdown. With live sending enabled, selecting an effect, built-in scene, microphone sensitivity or EQ sends it without a separate click.
- **Effects** — search by name or ID, set the speed or use the controller’s built-in microphone to react to sound.
- **Groups** — select several strips and send the same command to all of them. The panel shows the controls they share.
- **Local scenes** — dim the desk light, turn off the shelf and start an effect behind the monitor in one action. LumaLink saves devices, groups and scenes on your computer, with JSON backup and import.
- **Automation and tray** — configure offline schedules (fixed-time and NOAA sunrise/sunset with DST support), lock/unlock/suspend desktop hooks (including local scenes), a sleep timer, single-instance system tray mode (`--tray`), and headless CLI control (`lumalink ctl`).

## Compatible controllers

BLE protocol support is experimental. LumaLink checks the Bluetooth name and
verifies the matching writable GATT characteristic before enabling controls.

| Family | Protocol (GATT) | Bluetooth name starts with | Effects | Built-in scenes |
|---|---|---|---:|---:|
| MELK | FFF0 / FFF3 | `MELK-` | 213 | 28 |
| Lotus | FFF0 / FFF3 | `ELK-`, `ELK~`, `ELK_`, `XSL-`, `CLK-` | 29 | — |
| Triones / HappyLighting | FFD5 / FFD9 | `Triones-`, `Triones+`, `QHM-`, `LEDBlue-` | 20 | — |
| Magic Home / Zengge BLE | FFE5 / FFE9 | `LEDnet` (except `LEDnetWF`) | 20 | — |
| Zengge LEDnetWF | FFFF / FF01 | `LEDnetWF` | 20–23 | — |
| Govee BLE | `...1910` / `...2b11` | `Govee_H`, `ihoment_H`, `GBK_H` | — | — |

**LEDnetWF is experimental.** A user confirmed the new effect controls on a Mini RGB (`0x33`). Other models still need hardware testing.
A successful GATT write does not confirm a visible change. See [limitations and test plan](docs/lednetwf.md).

The table lists the app’s catalogues. [Hardware tests](docs/f6.md) cover one
**MELK-OA21 A1 on Linux**. Lotus, Triones, Magic Home, physical BLE on Windows
and multi-controller groups still need hardware testing.

## Installation

Use a **64-bit x86** computer with a BLE adapter. Linux requires BlueZ.
Windows requires the Visual C++ x64 runtime. Download the file for your
system from the [latest release](https://github.com/Adiker/LumaLink/releases/latest).
Replace `VERSION` with the version in the downloaded filename.

| System | Installation |
|---|---|
| Arch Linux / EndeavourOS | For the prebuilt AUR package, run `yay -S lumalink-bin`. Alternatively, install the downloaded package with `sudo pacman -U ./lumalink-VERSION-1-x86_64.pkg.tar.zst`. |
| Ubuntu 24.04 | Run `sudo apt install ./lumalink_VERSION_amd64.deb` in the download directory. |
| Linux AppImage | Run `chmod +x LumaLink-VERSION-x86_64.AppImage`, then `./LumaLink-VERSION-x86_64.AppImage`. |
| Windows x64 | Run `LumaLink-VERSION-x64.exe` and open LumaLink from Start. The installer is unsigned. |

On Arch, choose **one** AUR package. To build from source, use
`yay -S lumalink` for the stable release or `yay -S lumalink-git` for `main`.

## First connection

The steps below use the English interface. [Polish instructions](README.pl.md#pierwsze-połączenie) are also available.

1. Power on the controller, enable Bluetooth and disconnect the phone app.
2. Click **Scan**. Wait 10 seconds, check the device ID and click **Connect**.
3. Once connected, click **On**, pick a colour and click **Send colour**. Use **Send brightness** to send brightness separately.

**Sent** means the Bluetooth write completed. Check the strip to
confirm the result. See the [user guide](docs/quickstart.en.md) for saved
devices, groups, scenes and connection problems.

## Build from source

With Rustup and the [system dependencies](docs/quickstart.en.md#build-requirements)
installed, run these commands from the repository root.

```sh
cargo run --release --locked
cargo test --locked
```

The default build uses software rendering. For FemtoVG with OpenGL, run
`cargo run --release --locked --no-default-features --features femtovg`.
Pass `-- --version` to print the version, `-- --tray` to start hidden in the
system tray, `-- --probe` to test the UI without Bluetooth, or `lumalink ctl --help`
for headless CLI control (`list`, `scene`, `power`, `rgb`, `brightness`).

## Further reading

- [Documentation by topic](docs/README.md) — user guides, BLE protocol, architecture and test reports. Detailed technical notes are in Polish.
- [Release history](CHANGELOG.md) · [Report an issue](https://github.com/Adiker/LumaLink/issues)
- [GPL-3.0-only](COPYING) · [Third-party notices](THIRD_PARTY_NOTICES.md)

# Getting started with LumaLink

[English README](../README.md) · [Polski](quickstart.md) · [Documentation](README.md)

## Switch to English

On the top bar, open **Polski** next to the theme selector and choose
**English**. To switch back, choose **Polski**. Changes apply immediately,
including during a connection. LumaLink remembers your choice unless the
configuration is read only. Past events retain their original wording.

If the selector is missing, [upgrade to version 0.2.0 or later](../README.md#installation).

## Choose a theme

Use the dropdown to the right of the language selector. **System** follows
your desktop. **Light** and **Dark** use fixed palettes. **OLED** uses a
pure black background with dark controls. The app remembers your choice
when it can save settings. Changing the theme leaves your lights unchanged.

## Connect a strip

1. [Install LumaLink](../README.md#installation), power on the controller and enable Bluetooth. Disconnect any phone app using the strip.
2. Click **Scan** and wait 10 seconds. Check the identifier if several strips have the same name. **System cache** means the system remembers the device. It may be out of range.
3. Select your controller and click **Connect**. Connecting leaves the light unchanged.
4. Once ready, click **On**. Enter `#FF7020` and click **Send colour** to try orange. Adjust brightness with **Send brightness**.
5. **Sent** confirms the Bluetooth write. Check the light before repeating a command. **Disconnect** ends the session.

## Save a device

After scanning, select the controller, open **Saved**, enter a
name and click **Save as new**. Wait for **Saved**. After restarting, scan and connect manually.

If you change adapters or the device address changes, select the saved entry
and the matching scan result. Check both identifiers, click **Rebind / save name** and confirm. Existing groups and scenes
will keep using the saved entry.

## Control several strips

- **Groups** send one command to several devices. After scanning, open **Groups**, tick the devices, enter a name and click **Save new group**. Connect the selection. Disconnect before editing group membership.
- **Scenes** store separate settings for each device. Save your devices first. Open **Scenes → New**, name the scene and click **Add selection** or **Add target**.
- Click **Edit** for each device, set its values and click **Apply to target**. **Save** stores the scene locally. **Run saved scene** changes the lights.
- If only some lights respond, check each result before using **Retry selected**. After a manual disconnect, reconnect explicitly.

## Troubleshooting

| Symptom | What to try |
|---|---|
| No adapter | Check Bluetooth power and permissions. On Linux, run `systemctl is-active bluetooth` and `bluetoothctl show`. |
| No scan result | Disconnect the phone app, move the adapter closer to the strip and away from USB 3 cables, then scan again. |
| Incompatible profile | Check the [Bluetooth name](../README.md#compatible-controllers). The writable characteristic must match the service listed for that family. |
| Connection timed out | Check power, scan again and reconnect. Verify the light before sending another command. |
| Effects missing in a group | Select devices that share one effect catalogue. |
| AppImage fails without FUSE | Append `--appimage-extract-and-run` to the launch command. |

Open **Diagnostics** to find the step that failed. Remove
device names and identifiers from logs before [reporting an issue](https://github.com/Adiker/LumaLink/issues).

## Configuration and updates

Close the app before installing a newer package or replacing the AppImage.
Settings live outside the installation directory. The first upgrade from
configuration format 4 saves the original as `config.v4.bak` alongside
`config.json`. Older versions cannot read format 5. Keep the backup if you
plan to downgrade.

- Linux uses `$XDG_CONFIG_HOME/lumalink/config.json` or `~/.config/lumalink/config.json`.
- Windows uses `%LOCALAPPDATA%\LumaLink\config.json`.

## Build requirements

Install Rustup. The [toolchain file](../rust-toolchain.toml) selects the Rust version.

- **Ubuntu 24.04** — install `build-essential pkg-config libdbus-1-dev libfontconfig1-dev`.
- **Arch Linux** — install `base-devel dbus fontconfig`.
- **Windows x64** — install Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. Use the `x86_64-pc-windows-msvc` Rust host.

Follow the [build commands](../README.md#build-from-source). For an offline
build, download `lumalink-VERSION.tar.gz` and `SHA256SUMS` from the
[release](https://github.com/Adiker/LumaLink/releases/latest). Verify the
archive against its checksum, extract it and run `cargo build --release --frozen`
inside it. GitHub’s automatic source archives omit the vendored dependencies.

## Wheel and live controls

Scroll over a slider to change it by 5 units, or by 1 for EQ. A dropdown
moves one entry. **Live send** groups rapid edits over 60 ms and sends
the final value of each independent control. Effects, built-in scenes
and EQ select a mode, so only the last mode is sent. Use the buttons to
turn the controller microphone on or off. Disable live sending to browse
effects without starting them. See [LEDnetWF limitations](lednetwf.md).

If a solar event or location is missing, clock rules still run. The timer
assumes a fixed UTC offset. Restart the app after a daylight saving change
to recalculate future events. Missed actions are not replayed.

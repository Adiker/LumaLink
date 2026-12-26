// SPDX-License-Identifier: GPL-3.0-only

//! Autostart with the desktop session (hidden in system tray via `--tray`).
//! Uses an XDG autostart `.desktop` file on Linux and `HKCU\...\Run` on Windows,
//! with zero extra dependencies.

use std::io;

#[cfg(target_os = "linux")]
pub fn desktop_file_path() -> io::Result<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| io::Error::other("Missing XDG_CONFIG_HOME / HOME directory."))?;
    Ok(base.join("autostart").join("lumalink.desktop"))
}

#[cfg(any(target_os = "linux", test))]
pub fn render_desktop_entry(exec_path: &str) -> String {
    let escaped = exec_path.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=LumaLink\n\
         Comment=Control Bluetooth Low Energy LED lights\n\
         Exec=\"{escaped}\" --tray\n\
         Icon=lumalink\n\
         Terminal=false\n\
         Categories=Utility;\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(target_os = "linux")]
fn current_executable_path() -> io::Result<String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let s = appimage.to_string_lossy().into_owned();
        if !s.is_empty() {
            return Ok(s);
        }
    }
    let exe = std::env::current_exe()?;
    Ok(exe.to_string_lossy().into_owned())
}

#[cfg(target_os = "linux")]
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let path = desktop_file_path()?;
    set_enabled_at(&path, enabled, &current_executable_path()?)
}

#[cfg(any(target_os = "linux", test))]
pub fn set_enabled_at(path: &std::path::Path, enabled: bool, exec_path: &str) -> io::Result<()> {
    if enabled {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, render_desktop_entry(exec_path))?;
    } else if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    use std::ptr;

    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as isize;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            h_key: Hkey,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const std::ffi::c_void,
            phk_result: *mut Hkey,
            lpdw_disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            h_key: Hkey,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(h_key: Hkey, lp_value_name: *const u16) -> i32;
        fn RegCloseKey(h_key: Hkey) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let value_name = wide("LumaLink");
    let mut hkey: Hkey = 0;
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    let result = if enabled {
        let exe = std::env::current_exe()?;
        let cmd = wide(&format!("\"{}\" --tray", exe.display()));
        let rc = unsafe {
            RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr() as *const u8,
                (cmd.len() * 2) as u32,
            )
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc))
        }
    } else {
        let rc = unsafe { RegDeleteValueW(hkey, value_name.as_ptr()) };
        if rc == 0 || rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(rc))
        }
    };
    unsafe { RegCloseKey(hkey) };
    result
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn set_enabled(_enabled: bool) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Autostart is not supported on this platform.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_writes_and_removes_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("autostart").join("lumalink.desktop");
        set_enabled_at(&file, true, "/usr/bin/lumalink").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("Exec=\"/usr/bin/lumalink\" --tray"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
        set_enabled_at(&file, false, "/usr/bin/lumalink").unwrap();
        assert!(!file.exists());
        // Disabling again when already absent is a no-op.
        set_enabled_at(&file, false, "/usr/bin/lumalink").unwrap();
    }
}

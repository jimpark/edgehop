//! Start the tray app when the user logs in.
//!
//! - Windows: a value named `edgehop` under
//!   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! - macOS: a LaunchAgent, `~/Library/LaunchAgents/edgehop.tray.plist`.
//!
//! The OS entry is the only record; it isn't copied into config.json, so
//! the checkbox always shows what will actually happen at login.
//!
//! The entry points at the program that turned it on. If that program has
//! since moved, `refresh` points the entry at the new location.

use anyhow::Result;

pub use imp::{is_enabled, set_enabled};

/// If starting at login is on, make sure the entry points at this program.
pub fn refresh() -> Result<()> {
    if is_enabled()? {
        set_enabled(true)?;
    }
    Ok(())
}

#[cfg(windows)]
mod imp {
    use std::ptr::null_mut;

    use anyhow::{Result, bail};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
        RegGetValueW, RegSetKeyValueW,
    };

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager and Settings > Apps > Startup record that a Run
    /// entry is turned off. The entry itself stays in the Run key.
    const APPROVED_KEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const VALUE: &str = "edgehop";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Read a value from HKCU. Returns None if it doesn't exist.
    fn read(key: &str, flags: u32) -> Result<Option<Vec<u8>>> {
        let (key, value) = (wide(key), wide(VALUE));
        let mut size = 0u32;
        // SAFETY: valid NUL-terminated strings; a null buffer asks for the size.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                flags,
                null_mut(),
                null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            bail!("reading the startup entry failed (error {status})");
        }
        let mut buf = vec![0u8; size as usize];
        // SAFETY: `buf` holds `size` bytes, as the call above asked for.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                flags,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match status {
            ERROR_SUCCESS => {
                buf.truncate(size as usize);
                Ok(Some(buf))
            }
            ERROR_FILE_NOT_FOUND => Ok(None),
            _ => bail!("reading the startup entry failed (error {status})"),
        }
    }

    fn delete(key: &str) -> Result<()> {
        let (key, value) = (wide(key), wide(VALUE));
        // SAFETY: valid NUL-terminated strings.
        let status =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            bail!("removing the startup entry failed (error {status})");
        }
        Ok(())
    }

    fn command() -> Result<String> {
        // Quoted, because the path may contain spaces. No --settings: at
        // login, edgehop starts in the tray.
        Ok(format!("\"{}\"", std::env::current_exe()?.display()))
    }

    pub fn is_enabled() -> Result<bool> {
        if read(RUN_KEY, RRF_RT_REG_SZ)?.is_none() {
            return Ok(false);
        }
        // The first byte is even when the entry is allowed (02, 06) and odd
        // when it's been turned off (03, 07). No value means allowed.
        let disabled = read(APPROVED_KEY, RRF_RT_REG_BINARY)?
            .and_then(|b| b.first().copied())
            .is_some_and(|flag| flag & 1 == 1);
        Ok(!disabled)
    }

    pub fn set_enabled(on: bool) -> Result<()> {
        if !on {
            // Removing the Run entry is enough; Windows ignores a leftover
            // StartupApproved value. Remove it anyway to leave nothing behind.
            delete(RUN_KEY)?;
            return delete(APPROVED_KEY);
        }
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        let data = wide(&command()?);
        // SAFETY: `data` is a NUL-terminated UTF-16 string of the given byte length.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        if status != ERROR_SUCCESS {
            bail!("adding the startup entry failed (error {status})");
        }
        // If it was turned off in Task Manager, turning it on here should win.
        delete(APPROVED_KEY)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::fs;
    use std::path::PathBuf;

    use anyhow::{Context, Result};

    const LABEL: &str = "edgehop.tray";

    fn plist_path() -> Result<PathBuf> {
        Ok(dirs::home_dir()
            .context("no home folder")?
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn plist() -> Result<String> {
        let exe = std::env::current_exe()?;
        Ok(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
            escape(&exe.display().to_string())
        ))
    }

    pub fn is_enabled() -> Result<bool> {
        Ok(plist_path()?.exists())
    }

    /// The agent takes effect at the next login. It isn't loaded now: this
    /// program is already running.
    pub fn set_enabled(on: bool) -> Result<()> {
        let path = plist_path()?;
        if !on {
            return match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(e).with_context(|| format!("removing {}", path.display()))
                }
                _ => Ok(()),
            };
        }
        let contents = plist()?;
        if fs::read_to_string(&path).is_ok_and(|c| c == contents) {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use anyhow::{Result, bail};

    pub fn is_enabled() -> Result<bool> {
        Ok(false)
    }

    pub fn set_enabled(_on: bool) -> Result<()> {
        bail!("starting at login isn't supported on this system")
    }
}

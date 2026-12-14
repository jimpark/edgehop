//! Only one tray app per user.
//!
//! The running app holds an exclusive lock on a file. The OS releases the
//! lock when the process exits, even if it crashes, so a lock file left on
//! disk never blocks the next start.
//!
//! A second launch that wants the settings window can't open its own, so it
//! leaves a request file for the running app, which checks for it a few
//! times a second. A file needs no network port, so no firewall prompts.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Held for as long as this process is the running tray app.
pub struct InstanceLock {
    _file: File,
}

pub enum Acquired {
    First(InstanceLock),
    AlreadyRunning,
}

fn dir() -> Result<PathBuf> {
    let dir = dirs::data_local_dir()
        .context("no local data folder on this system")?
        .join("edgehop");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

fn show_request_path() -> Result<PathBuf> {
    Ok(dir()?.join("show-settings.request"))
}

pub fn acquire() -> Result<Acquired> {
    let path = dir()?.join("tray.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {
            // A request left by an instance that started while the last one
            // was shutting down is stale.
            take_show_request();
            Ok(Acquired::First(InstanceLock { _file: file }))
        }
        Err(TryLockError::WouldBlock) => Ok(Acquired::AlreadyRunning),
        Err(TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("locking {}", path.display()))
        }
    }
}

/// Ask the running app to open its settings window.
pub fn request_show() -> Result<()> {
    let path = show_request_path()?;
    fs::write(&path, b"").with_context(|| format!("writing {}", path.display()))
}

/// Whether another launch asked for the settings window. Clears the request.
pub fn take_show_request() -> bool {
    show_request_path().is_ok_and(|p| fs::remove_file(p).is_ok())
}

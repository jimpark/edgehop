//! edgehop: switch Logitech Easy-Switch keyboards and mice between computers.
//!
//! Two programs share this library:
//! - `edgehop`: the command line (`list`, `switch`); with no command it
//!   starts the tray app.
//! - `edgehop-tray`: the tray app. A GUI program on Windows, so it never
//!   opens a console window.

pub mod app;
mod autostart;
pub mod config;
pub mod hidpp;
mod instance;
mod platform;
mod watcher;

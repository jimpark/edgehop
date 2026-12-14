// A GUI program on Windows, so starting it never opens a console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    // `--settings` opens the settings window at startup; otherwise edgehop
    // starts in the tray (after the first run).
    let show_settings = std::env::args().any(|a| a == "--settings");
    edgehop::app::run(show_settings)
}

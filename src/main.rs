use std::process::Command as Process;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use edgehop::hidpp::{self, Device, Kind};
use hidapi::HidApi;

#[derive(Parser)]
#[command(
    version,
    about = "Switch Logitech Easy-Switch keyboards and mice between computers",
    long_about = "Switch Logitech Easy-Switch keyboards and mice between computers.\n\n\
                  Run with no command to start the tray app (edgehop-tray), which \
                  switches when the cursor reaches a screen edge."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List Logitech devices and their Easy-Switch channels
    List {
        /// Also list every Logitech HID interface, for troubleshooting
        #[arg(long)]
        raw: bool,
    },
    /// Switch devices to an Easy-Switch channel (the 1/2/3 buttons)
    Switch {
        /// Channel number, as printed on the device
        #[arg(value_parser = clap::value_parser!(u8).range(1..=8))]
        channel: u8,
        /// Only switch devices whose name contains this text (case-insensitive)
        #[arg(short, long)]
        device: Option<String>,
        /// Show what would be switched without switching
        #[arg(long)]
        dry_run: bool,
    },
    /// Run the tray app in this terminal, printing any errors here
    Tray,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let command = match cli.command {
        None => return start_tray(),
        Some(Command::Tray) => return edgehop::app::run(true),
        Some(command) => command,
    };
    let api = HidApi::new().context("initializing hidapi")?;
    match command {
        Command::List { raw } => list(&api, raw),
        Command::Switch {
            channel,
            device,
            dry_run,
        } => switch(&api, channel, device.as_deref(), dry_run),
        Command::Tray => unreachable!("handled above"),
    }
}

/// Start edgehop-tray, which is installed next to this program, and return.
/// If it's already running, the new copy opens the running one's settings
/// window and exits.
fn start_tray() -> Result<()> {
    let exe = std::env::current_exe()?.with_file_name(format!(
        "edgehop-tray{}",
        std::env::consts::EXE_SUFFIX
    ));
    Process::new(&exe)
        .arg("--settings")
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    println!("Opening edgehop.");
    Ok(())
}

fn list(api: &HidApi, raw: bool) -> Result<()> {
    if raw {
        println!("Logitech HID interfaces:");
        for info in api
            .device_list()
            .filter(|i| i.vendor_id() == hidpp::LOGITECH_VID)
        {
            println!(
                "  {:04x}:{:04x}  usage {:04x}:{:04x}  {}{}",
                info.vendor_id(),
                info.product_id(),
                info.usage_page(),
                info.usage(),
                info.product_string().unwrap_or("?"),
                if hidpp::is_hidpp_interface(info) {
                    "  [HID++]"
                } else {
                    ""
                }
            );
        }
        println!();
    }

    let devices = hidpp::find_devices(api);
    if devices.is_empty() {
        println!(
            "No HID++ 2.0 Logitech devices found. Move the mouse or press a key to wake them, then try again."
        );
        return Ok(());
    }
    for d in &devices {
        let channels = if d.supports_switch() {
            match d.host_info() {
                Ok(h) => format!("channel {} of {}", h.current, h.count),
                Err(e) => format!("Easy-Switch, channel unknown ({e})"),
            }
        } else {
            "no Easy-Switch".to_string()
        };
        println!(
            "{:<34} {:<9} {:<32} {}",
            d.name,
            d.kind,
            d.connection(),
            channels
        );
    }
    Ok(())
}

fn switch(api: &HidApi, channel: u8, filter: Option<&str>, dry_run: bool) -> Result<()> {
    let filter = filter.map(str::to_lowercase);
    let mut targets: Vec<Device> = hidpp::find_devices(api)
        .into_iter()
        .filter(Device::supports_switch)
        .filter(|d| {
            filter
                .as_deref()
                .is_none_or(|f| d.name.to_lowercase().contains(f))
        })
        .collect();
    if targets.is_empty() {
        bail!("no Easy-Switch devices found; run `edgehop list` to see what is connected");
    }

    // Keyboards first: once the mouse leaves, this computer no longer sees
    // the cursor, so a failure after that would leave the keyboard behind.
    targets.sort_by_key(|d| d.kind == Kind::Pointer);

    let mut failures = 0;
    for d in &targets {
        let info = match d.host_info() {
            Ok(info) => info,
            Err(e) => {
                eprintln!("{}: cannot read channel: {e}", d.name);
                failures += 1;
                continue;
            }
        };
        if channel > info.count {
            eprintln!("{}: has only {} channels", d.name, info.count);
            failures += 1;
        } else if info.current == channel {
            println!("{}: already on channel {channel}", d.name);
        } else if dry_run {
            println!(
                "{}: would switch from channel {} to {channel}",
                d.name, info.current
            );
        } else {
            match d.switch_to(channel) {
                Ok(()) => println!("{}: switched to channel {channel}", d.name),
                Err(e) => {
                    eprintln!("{}: switch failed: {e}", d.name);
                    failures += 1;
                }
            }
        }
    }
    if failures > 0 {
        bail!("{failures} device(s) could not be switched");
    }
    Ok(())
}

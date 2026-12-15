//! Background thread: watches the cursor and switches devices when a rule fires.
//!
//! It owns all HID handles. Finding devices takes a few seconds (empty
//! receiver slots have to time out), so it scans once and reuses the result,
//! scanning again only when asked or when a switch fails.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::config::{Config, Rule};
use crate::hidpp::{self, Device, Kind};
use crate::{instance, platform};

const TICK: Duration = Duration::from_millis(15);
/// How often to look for a settings-window request from another launch.
const SHOW_REQUEST_POLL: Duration = Duration::from_millis(500);
/// With no devices found (for example, they're on another computer), look
/// again this often.
const EMPTY_RESCAN: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct DeviceSummary {
    pub name: String,
    pub kind: Kind,
    /// Current Easy-Switch channel, if the device has Easy-Switch.
    pub channel: Option<u8>,
}

#[derive(Default, Clone)]
pub struct Status {
    pub devices: Vec<DeviceSummary>,
    /// The Easy-Switch channel that leads to this computer. Learned when a
    /// scan reaches a device (it can only answer while connected here), and
    /// kept when a switch moves the devices elsewhere.
    pub this_channel: Option<u8>,
    pub scanning: bool,
    pub message: String,
}

pub struct Shared {
    pub config: Mutex<Config>,
    pub status: Mutex<Status>,
    pub rescan: AtomicBool,
    /// Set when another launch of edgehop asked for the settings window.
    pub show_requested: AtomicBool,
}

impl Shared {
    pub fn new(config: Config) -> Self {
        Shared {
            config: Mutex::new(config),
            status: Mutex::new(Status::default()),
            rescan: AtomicBool::new(true),
            show_requested: AtomicBool::new(false),
        }
    }

    fn set_message(&self, message: String) {
        self.status.lock().unwrap().message = message;
    }
}

/// Start the watcher. `notify` is called whenever the status changes.
pub fn spawn(shared: Arc<Shared>, notify: impl Fn() + Send + 'static) {
    platform::prevent_app_nap();
    thread::spawn(move || {
        let api = match HidApi::new() {
            Ok(api) => api,
            Err(e) => {
                shared.set_message(format!("Cannot open HID devices: {e}"));
                notify();
                return;
            }
        };
        Watcher {
            shared,
            notify: Box::new(notify),
            api,
            devices: Vec::new(),
            last_scan: None,
            dwell: Vec::new(),
        }
        .run();
    });
}

/// Per-rule edge state.
#[derive(Clone, Copy)]
struct Dwell {
    /// When the cursor reached the edge.
    since: Option<Instant>,
    /// False after the rule fires, until the cursor leaves the edge. Without
    /// this, a rule that leaves the mouse here (keyboard only) would fire
    /// again and again.
    armed: bool,
}

const FRESH: Dwell = Dwell {
    since: None,
    armed: true,
};

struct Watcher {
    shared: Arc<Shared>,
    notify: Box<dyn Fn() + Send>,
    api: HidApi,
    devices: Vec<Device>,
    last_scan: Option<Instant>,
    dwell: Vec<Dwell>,
}

impl Watcher {
    fn run(mut self) {
        let mut last_show_poll = Instant::now();
        loop {
            thread::sleep(TICK);

            if last_show_poll.elapsed() >= SHOW_REQUEST_POLL {
                last_show_poll = Instant::now();
                if instance::take_show_request() {
                    self.shared.show_requested.store(true, Ordering::Relaxed);
                    (self.notify)();
                }
            }

            let rescan_due = self.last_scan.is_none_or(|t| {
                self.devices.is_empty() && t.elapsed() >= EMPTY_RESCAN
            });
            if self.shared.rescan.swap(false, Ordering::Relaxed) || rescan_due {
                self.scan();
            }

            let config = self.shared.config.lock().unwrap().clone();
            self.dwell.resize(config.rules.len(), FRESH);
            if !config.enabled {
                self.dwell.fill(FRESH);
                continue;
            }
            let Some((pos, desktop)) = platform::cursor_and_desktop() else {
                continue;
            };

            for (i, rule) in config.rules.iter().enumerate() {
                let state = &mut self.dwell[i];
                if !desktop.touches(rule.edge, pos) {
                    *state = FRESH;
                    continue;
                }
                if !state.armed {
                    continue;
                }
                let since = *state.since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(rule.dwell_ms.into()) {
                    *state = Dwell {
                        since: None,
                        armed: false,
                    };
                    self.fire(rule, &config);
                }
            }
        }
    }

    fn scan(&mut self) {
        self.shared.status.lock().unwrap().scanning = true;
        (self.notify)();

        // Close the old handles before reopening, and pick up interfaces
        // that appeared since the last scan (a Bluetooth device returning).
        self.devices.clear();
        let _ = self.api.refresh_devices();
        self.devices = hidpp::find_devices(&self.api);
        self.last_scan = Some(Instant::now());

        let summaries = self
            .devices
            .iter()
            .map(|d| DeviceSummary {
                name: d.name.clone(),
                kind: d.kind,
                channel: d.host_info().ok().map(|h| h.current),
            })
            .collect::<Vec<_>>();
        {
            let mut status = self.shared.status.lock().unwrap();
            if let Some(c) = summaries.iter().find_map(|d| d.channel) {
                status.this_channel = Some(c);
            }
            status.devices = summaries;
            status.scanning = false;
        }
        (self.notify)();
    }

    fn fire(&mut self, rule: &Rule, config: &Config) {
        let target = config.computer_name(rule.channel);
        if rule.devices.is_empty() {
            self.shared
                .set_message(format!("A rule for {target} has no devices selected."));
            (self.notify)();
            return;
        }

        let mut failed = self.switch(&rule.devices, rule.channel);
        if !failed.is_empty() {
            // A handle may be stale (receiver replugged, Bluetooth
            // reconnected). Look again and retry what didn't switch.
            self.scan();
            failed = self.switch(&failed, rule.channel);
        }

        let switched: Vec<&str> = rule
            .devices
            .iter()
            .filter(|n| !failed.contains(n))
            .map(String::as_str)
            .collect();
        let mut message = String::new();
        if !switched.is_empty() {
            message = format!("Switched {} to {target}.", switched.join(", "));
        }
        if !failed.is_empty() {
            message = format!("{message} Could not switch {}.", failed.join(", "))
                .trim()
                .to_string();
        }
        {
            let mut status = self.shared.status.lock().unwrap();
            for d in status.devices.iter_mut() {
                if switched.contains(&d.name.as_str()) {
                    d.channel = Some(rule.channel);
                }
            }
            status.message = message;
        }
        (self.notify)();
    }

    /// Switch the named devices, keyboards first: once the mouse leaves, this
    /// computer stops seeing the cursor. Returns the names that failed.
    fn switch(&self, names: &[String], channel: u8) -> Vec<String> {
        let mut targets: Vec<&Device> = self
            .devices
            .iter()
            .filter(|d| d.supports_switch() && names.contains(&d.name))
            .collect();
        targets.sort_by_key(|d| d.kind == Kind::Pointer);

        let mut failed: Vec<String> = names
            .iter()
            .filter(|n| !targets.iter().any(|d| &d.name == *n))
            .cloned()
            .collect();
        for d in targets {
            if d.switch_to(channel).is_err() {
                failed.push(d.name.clone());
            }
        }
        failed
    }
}

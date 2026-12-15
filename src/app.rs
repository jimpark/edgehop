//! Tray icon and settings window.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};

use anyhow::{Result, anyhow};
use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::autostart;
use crate::config::{Config, Edge, Rule};
use crate::instance::{self, Acquired};
use crate::watcher::{self, Shared};

enum TrayCommand {
    Show,
    ToggleEnabled,
    Quit,
}

/// Run the tray app. The settings window opens at startup if
/// `show_settings` is set or there are no saved settings yet; otherwise
/// edgehop starts in the tray.
///
/// If the tray app is already running, this returns at once, after asking
/// the running app to open its settings window if `show_settings` is set.
pub fn run(show_settings: bool) -> Result<()> {
    // Hold the lock until run_native returns, i.e. for the life of the app.
    let _lock = match instance::acquire()? {
        Acquired::First(lock) => lock,
        Acquired::AlreadyRunning => {
            if show_settings {
                instance::request_show()?;
                eprintln!("edgehop is already running; opened its settings window.");
            } else {
                eprintln!("edgehop is already running.");
            }
            return Ok(());
        }
    };

    let (config, existed) = Config::load();
    let viewport = egui::ViewportBuilder::default()
        .with_title("edgehop")
        // Tall enough for the computers, devices and one rule without
        // scrolling.
        .with_inner_size([600.0, 640.0])
        .with_min_inner_size([380.0, 300.0])
        .with_visible(show_settings || !existed);
    // The title bar and taskbar icon. On macOS the app bundle's icon is used.
    #[cfg(windows)]
    let viewport = {
        const N: usize = 256;
        viewport.with_icon(Arc::new(egui::IconData {
            rgba: icon_rgba(N, 4),
            width: N as u32,
            height: N as u32,
        }))
    };
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "edgehop",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, config)?))),
    )
    .map_err(|e| anyhow!("{e}"))
}

struct App {
    shared: Arc<Shared>,
    /// The config being edited; copied to `shared` and saved when it changes.
    config: Config,
    saved: Config,
    save_error: Option<String>,
    tray: Option<TrayIcon>,
    enabled_item: CheckMenuItem,
    commands: Receiver<TrayCommand>,
    /// Read from the OS, which is the only record of this setting.
    start_at_login: bool,
    autostart_error: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, config: Config) -> Result<Self> {
        let shared = Arc::new(Shared::new(config.clone()));

        // Start the watcher only now: on Windows the event loop has made the
        // process DPI-aware, so cursor and screen coordinates agree.
        let ctx = cc.egui_ctx.clone();
        watcher::spawn(Arc::clone(&shared), move || ctx.request_repaint());

        let settings_item = MenuItem::new("Settings…", true, None);
        let enabled_item = CheckMenuItem::new("Enabled", true, config.enabled, None);
        let quit_item = MenuItem::new("Quit edgehop", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &settings_item,
            &enabled_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])?;

        // Tray events arrive on the event-loop thread, possibly while the
        // window is hidden. Queue them and wake `App::logic`, which still runs
        // while hidden.
        let (tx, commands) = channel();
        let (settings_id, enabled_id, quit_id) = (
            settings_item.id().clone(),
            enabled_item.id().clone(),
            quit_item.id().clone(),
        );
        let menu_tx: Sender<TrayCommand> = tx.clone();
        let ctx = cc.egui_ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let command = if event.id == settings_id {
                TrayCommand::Show
            } else if event.id == enabled_id {
                TrayCommand::ToggleEnabled
            } else if event.id == quit_id {
                TrayCommand::Quit
            } else {
                return;
            };
            let _ = menu_tx.send(command);
            ctx.request_repaint();
        })));
        let ctx = cc.egui_ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx.send(TrayCommand::Show);
                ctx.request_repaint();
            }
        }));

        let tray = TrayIconBuilder::new()
            .with_tooltip("edgehop")
            .with_icon(tray_icon_image())
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        // If this program moved since starting at login was turned on, point
        // the login entry here.
        let autostart_error = autostart::refresh().err().map(|e| format!("{e:#}"));

        Ok(App {
            shared,
            saved: config.clone(),
            config,
            save_error: None,
            tray: Some(tray),
            enabled_item,
            commands,
            start_at_login: autostart::is_enabled().unwrap_or(false),
            autostart_error,
        })
    }

    /// Push edits to the watcher and to disk.
    fn sync_config(&mut self) {
        if self.config == self.saved {
            return;
        }
        *self.shared.config.lock().unwrap() = self.config.clone();
        self.enabled_item.set_checked(self.config.enabled);
        self.save_error = self.config.save().err().map(|e| format!("{e:#}"));
        self.saved = self.config.clone();
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut commands: Vec<TrayCommand> = self.commands.try_iter().collect();
        // Another launch of edgehop asked for the settings window.
        if self.shared.show_requested.swap(false, Ordering::Relaxed) {
            commands.push(TrayCommand::Show);
        }
        for command in commands {
            match command {
                TrayCommand::Show => {
                    // It may have been changed in Task Manager or System
                    // Settings since we last looked.
                    if let Ok(on) = autostart::is_enabled() {
                        self.start_at_login = on;
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::ToggleEnabled => self.config.enabled = !self.config.enabled,
                TrayCommand::Quit => {
                    self.sync_config();
                    // Remove the icon now; exiting without this can leave a
                    // dead icon in the Windows tray until hovered.
                    self.tray.take();
                    std::process::exit(0);
                }
            }
        }

        // Closing the window hides it; edgehop keeps running in the tray.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        self.sync_config();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let status = self.shared.status.lock().unwrap().clone();
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            // Fill the window in both directions instead of shrinking to the
            // content, so the scroll bar sits at the window edge and the
            // content reflows when the window is resized.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Reflow when narrow, but don't stretch fields and rule
                    // cards across a maximized window.
                    ui.set_max_width(ui.available_width().min(720.0));
                    self.settings_ui(ui, &status);
                });
        });
        self.sync_config();
    }
}

impl App {
    fn settings_ui(&mut self, ui: &mut egui::Ui, status: &watcher::Status) {
        ui.checkbox(
            &mut self.config.enabled,
            "Switch computers when the cursor reaches a screen edge",
        );
        let mut start_at_login = self.start_at_login;
        if ui
            .checkbox(&mut start_at_login, "Start edgehop when I log in")
            .changed()
        {
            match autostart::set_enabled(start_at_login) {
                Ok(()) => {
                    self.start_at_login = start_at_login;
                    self.autostart_error = None;
                }
                Err(e) => self.autostart_error = Some(format!("{e:#}")),
            }
        }
        if let Some(e) = &self.autostart_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Can't change starting at login: {e}"),
            );
        }

        ui.add_space(8.0);
        ui.separator();
        ui.strong("Computers");
        ui.weak("Name each Easy-Switch channel (the 1, 2, 3 buttons on your devices).");
        for (i, name) in self.config.computers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("Channel {}", i + 1));
                // Stretch with the window.
                ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
            });
        }

        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("Devices");
            if status.scanning {
                ui.spinner();
                ui.weak("Scanning…");
            } else if ui.small_button("Rescan").clicked() {
                self.shared.rescan.store(true, Ordering::Relaxed);
            }
        });
        // Not the devices' current channel: after a switch they report the
        // other computer's.
        let this_channel = status.this_channel;
        if status.devices.is_empty() && !status.scanning {
            ui.weak("No Logitech devices found. Move the mouse or press a key, then Rescan.");
        }
        for d in &status.devices {
            let channel = match d.channel {
                Some(c) => format!("channel {c}"),
                None => "no Easy-Switch".to_string(),
            };
            ui.add(egui::Label::new(format!("{}  ·  {}  ·  {}", d.name, d.kind, channel)).wrap());
        }
        if let Some(c) = this_channel {
            ui.weak(format!(
                "This computer is {} (channel {c}).",
                self.config.computer_name(c)
            ));
        }

        ui.add_space(8.0);
        ui.separator();
        ui.strong("Rules");

        // Offer every device we've seen, plus any a rule names that isn't
        // connected right now.
        let mut known: Vec<String> = status
            .devices
            .iter()
            .filter(|d| d.channel.is_some())
            .map(|d| d.name.clone())
            .collect();
        for rule in &self.config.rules {
            for name in &rule.devices {
                if !known.contains(name) {
                    known.push(name.clone());
                }
            }
        }

        let computers: Vec<String> = (1..=3).map(|c| self.config.computer_name(c)).collect();
        let mut remove = None;
        for (i, rule) in self.config.rules.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                // Span the window. Inside the frame, available width already
                // excludes the frame's margin, so this doesn't grow each frame.
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(format!("Rule {}", i + 1));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
                // Wrapped rows: on a narrow window the sentence continues on
                // the next line instead of being cut off.
                ui.horizontal_wrapped(|ui| {
                    ui.label("When the cursor stays at the");
                    egui::ComboBox::from_id_salt(("edge", i))
                        .selected_text(rule.edge.label())
                        .width(80.0)
                        .show_ui(ui, |ui| {
                            for edge in Edge::ALL {
                                ui.selectable_value(&mut rule.edge, edge, edge.label());
                            }
                        });
                    ui.label("edge for");
                    ui.add(
                        egui::DragValue::new(&mut rule.dwell_ms)
                            .range(0..=5000)
                            .speed(10)
                            .suffix(" ms"),
                    );
                    ui.label("switch to");
                    egui::ComboBox::from_id_salt(("computer", i))
                        .selected_text(&computers[rule.channel as usize - 1])
                        .show_ui(ui, |ui| {
                            for (c, name) in (1u8..).zip(&computers) {
                                ui.selectable_value(&mut rule.channel, c, name);
                            }
                        });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Devices:");
                    for name in &known {
                        let mut on = rule.devices.contains(name);
                        let connected = status.devices.iter().any(|d| &d.name == name);
                        let label = if connected {
                            name.clone()
                        } else {
                            format!("{name} (not connected)")
                        };
                        if ui.checkbox(&mut on, label).changed() {
                            if on {
                                rule.devices.push(name.clone());
                            } else {
                                rule.devices.retain(|n| n != name);
                            }
                        }
                    }
                });
                let warn = ui.visuals().warn_fg_color;
                if rule.devices.is_empty() {
                    ui.colored_label(warn, "Select at least one device.");
                }
                if this_channel == Some(rule.channel) {
                    ui.colored_label(warn, "That's this computer, so this rule does nothing.");
                }
            });
        }
        if let Some(i) = remove {
            self.config.rules.remove(i);
        }
        if ui.button("Add rule").clicked() {
            let channel = match this_channel {
                Some(2) => 1,
                _ => 2,
            };
            self.config.rules.push(Rule {
                channel,
                devices: known.clone(),
                ..Rule::default()
            });
        }

        ui.add_space(8.0);
        ui.separator();
        if !status.message.is_empty() {
            ui.label(&status.message);
        }
        if let Some(e) = &self.save_error {
            ui.colored_label(ui.visuals().error_fg_color, format!("Can't save settings: {e}"));
        }
        if let Some(path) = Config::path() {
            ui.weak(format!("Settings file: {}", path.display()));
        }
    }
}

/// The edgehop icon as `size`×`size` RGBA: a blue rounded square with a white
/// arrow, drawn in code so there's no image file to ship. `samples` per axis
/// smooth the edges; 1 gives crisp pixels at the 32×32 it's designed for.
/// packaging/make_icon.py draws the same icon for the app bundle and installer.
fn icon_rgba(size: usize, samples: usize) -> Vec<u8> {
    const BLUE: [u32; 3] = [0x2F, 0x6F, 0xEB];
    const WHITE: [u32; 3] = [255, 255, 255];
    // Coordinates on the 32-unit grid the icon is designed on.
    let color = |gx: f32, gy: f32| {
        // Rounded square from 1 to 31 with radius 7.
        let dx = (8.0 - gx).max(gx - 24.0).max(0.0);
        let dy = (8.0 - gy).max(gy - 24.0).max(0.0);
        if dx * dx + dy * dy > 49.0 {
            return None;
        }
        let shaft = (13.0..19.0).contains(&gy) && (7.0..17.0).contains(&gx);
        let head = (16.0..25.0).contains(&gx) && (gy - 16.0).abs() < 25.0 - gx;
        Some(if shaft || head { WHITE } else { BLUE })
    };
    let scale = 32.0 / size as f32;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for sy in 0..samples {
                for sx in 0..samples {
                    let gx = (x as f32 + (sx as f32 + 0.5) / samples as f32) * scale;
                    let gy = (y as f32 + (sy as f32 + 0.5) / samples as f32) * scale;
                    if let Some(c) = color(gx, gy) {
                        sum.iter_mut().zip(c).for_each(|(s, c)| *s += c);
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let px = &mut rgba[(y * size + x) * 4..][..4];
                px[..3]
                    .iter_mut()
                    .zip(sum)
                    .for_each(|(p, s)| *p = (s / hits) as u8);
                px[3] = (255 * hits / (samples * samples) as u32) as u8;
            }
        }
    }
    rgba
}

fn tray_icon_image() -> Icon {
    const N: usize = 32;
    Icon::from_rgba(icon_rgba(N, 1), N as u32, N as u32).expect("valid icon size")
}

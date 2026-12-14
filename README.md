# edgehop

Switch Logitech Easy-Switch keyboards and mice to another computer when the
cursor reaches a screen edge. Runs on Windows and macOS.

Each computer runs its own copy of edgehop. When the cursor stays at an edge
you've set up, edgehop sends your keyboard and mouse the same command as
pressing their Easy-Switch button. The computers never talk to each other, so
edgehop works on networks where Logitech Flow can't find the other computer.

Tested with an MX Keys keyboard and an M720 Triathlon mouse on a Unifying
receiver. Other HID++ 2.0 devices with Easy-Switch should work too.

## Build

```sh
cargo build --release
```

This builds two programs in `target/release`; keep them in the same folder:

- `edgehop`: the command line.
- `edgehop-tray`: the tray app. On Windows it's a GUI program, so it never
  opens a console window.

Build the macOS version on a Mac.

## Use

```sh
edgehop                # start the tray app with the settings window open
edgehop list           # list devices and their current channels
edgehop switch 2       # switch every Easy-Switch device to channel 2
edgehop switch 2 --device mx --dry-run
edgehop tray           # run the tray app here, printing errors to this terminal
```

In the settings window:

- **Computers** names each Easy-Switch channel.
- **Rules** say which edge, how long the cursor has to stay there, which
  computer to switch to, and which devices to send.

Closing the window keeps edgehop running in the tray. Click the tray icon to
open the settings again, or use its menu to turn switching off or quit.

Settings are saved to `config.json` in `%APPDATA%\edgehop` on Windows and
`~/Library/Application Support/edgehop` on macOS.

To start edgehop at login, add `edgehop-tray` to the Windows Startup folder
(`shell:startup`) or to Login Items on macOS.

## How it works

- **Switching** uses Logitech's HID++ 2.0 protocol: feature `0x1814`
  (Change Host), function 1, with a 0-based host index. Keyboards are switched
  before the mouse, because once the mouse leaves, this computer no longer sees
  the cursor.
- **Edges** are the outer edges of the whole desktop, across all displays.
  After a rule fires, it waits for the cursor to leave the edge before it can
  fire again.
- **Finding devices** takes a few seconds, because empty receiver slots have
  to time out. The tray app scans once and reuses the result. It scans again
  if a switch fails. A device that's asleep doesn't answer, so press a key or
  move the mouse and click Rescan.

## Notes

- On macOS, edgehop may need Input Monitoring permission
  (System Settings → Privacy & Security) to talk to the keyboard.
- Only one tray app runs per user. Starting another (for example, running
  `edgehop` again) opens the running app's settings window instead. The lock
  is `tray.lock` in `%LOCALAPPDATA%\edgehop` on Windows and
  `~/Library/Application Support/edgehop` on macOS. The OS releases it when
  the app exits, even after a crash.

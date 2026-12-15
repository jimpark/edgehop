# edgehop

Switch Logitech Easy-Switch keyboards and mice to another computer when the
cursor reaches a screen edge. Runs on Windows and macOS.

Each computer runs its own copy of edgehop. When the cursor stays at an edge
you've set up, edgehop sends your keyboard and mouse the same command as
pressing their Easy-Switch button. The computers never talk to each other, so
edgehop works on networks where Logitech Flow can't find the other computer.

Tested with an MX Keys keyboard and an M720 Triathlon mouse on a Unifying
receiver. Other HID++ 2.0 devices with Easy-Switch should work too.

## Install

Download edgehop from the
[releases page](https://github.com/jimpark/edgehop/releases).

- **macOS:** unzip `edgehop-v<version>-macos-arm64.zip` (Apple silicon) or
  `edgehop-v<version>-macos-x64.zip` (Intel) and move `edgehop.app` to
  Applications. The app is signed with a Developer ID and notarized by Apple,
  so it opens without a malware warning.
- **Windows:** run `edgehop-v<version>-windows-x64-setup.exe`.

## Build

```sh
cargo build --release
```

This builds two programs in `target/release`; keep them in the same folder:

- `edgehop`: the command line.
- `edgehop-tray`: the tray app. On Windows it's a GUI program, so it never
  opens a console window.

Build the macOS version on a Mac.

### With just

The [`justfile`](justfile) has recipes for the usual tasks. Run `just` to
list them.

```sh
just build             # build both programs for this computer
just run list          # run the command line
just tray              # run the tray app, printing errors to this terminal
just check             # lint and test
```

On a Mac, `just bundle` builds `edgehop.app` in `target/dist/<arch>`, for this
Mac's architecture or the one you name (`just bundle x64`). Run `just setup`
once first to install both macOS Rust targets. The app opens the settings
window, has no Dock icon, and has App Nap turned off.

`just bundle` signs the app with the "Developer ID Application"
certificate in your keychain. Set `EDGEHOP_SIGN_ID` to choose another, or to
`-` for an ad hoc signature, which other Macs reject. `just notarize` builds
the app, submits it to Apple and staples the ticket. It reads the notary
credentials from the `edgehop-notary` keychain profile (set
`EDGEHOP_NOTARY_PROFILE` to use another), which you create once with:

```sh
xcrun notarytool store-credentials edgehop-notary --apple-id <Apple ID> --team-id <team ID>
```

`just package-mac` notarizes the app for Apple silicon and Intel and zips
each, and `just upload-mac` uploads the zips to the existing GitHub release
for the version in `Cargo.toml`.

On Windows, `just package-win` builds the installer
`target/dist/edgehop-v<version>-windows-x64-setup.exe` and its checksum with
[Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install JRSoftware.InnoSetup`). `just upload-win` uploads both to the
existing GitHub release. The installer needs no admin rights: it installs
for the current user in `%LOCALAPPDATA%\Programs\edgehop`, adds a Start menu
entry, and can add the `edgehop` command to PATH. Uninstalling also removes
the start-at-login entry, but keeps your settings.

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

### Start at login

Tick **Start edgehop when I log in** in the settings window. edgehop then
starts in the tray each time you log in. Before turning it on, put the
programs where they'll stay (for example, copy the release build out of
`target`), because the login entry points at the copy you're running.
If you move edgehop later, run the new copy once and it updates the entry.

- **Windows:** a value named `edgehop` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. It's listed in Task
  Manager's Startup apps. Turning it off there shows here too, and ticking
  the box here turns it back on.
- **macOS:** a LaunchAgent at `~/Library/LaunchAgents/edgehop.tray.plist`.
  It takes effect at your next login. macOS may show a "Background Items
  Added" notice.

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

# Run `just` to list the recipes.

# Read here, not with a shell command, so it works on Windows too.
version := replace_regex(read("Cargo.toml"), '(?s)^.*?\nversion = "([^"]+)".*$', '$1')
dist := "target/dist"

# macOS signing. Set EDGEHOP_SIGN_ID=- for an ad hoc signature, which
# Gatekeeper rejects on other Macs. The notary profile is the name given to
# `xcrun notarytool store-credentials`.
sign_id := env("EDGEHOP_SIGN_ID", "Developer ID Application")
notary_profile := env("EDGEHOP_NOTARY_PROFILE", "edgehop-notary")

set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Builds don't embed the builder's home folder in panic messages.
export RUSTFLAGS := "--remap-path-prefix=" + home_directory() + "=/build"

# List the recipes.
default:
    @just --list --unsorted

# Build both programs for this computer.
build:
    cargo build --release --locked

# Run the command line, for example `just run list` or `just run switch 2 --dry-run`.
run *args:
    cargo run --release --locked --bin edgehop -- {{ args }}

# Run the tray app here, printing errors to this terminal.
tray:
    cargo run --release --locked --bin edgehop -- tray

# Lint and test.
check:
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked

# Format the code.
fmt:
    cargo fmt

# Install the Rust targets that the macOS recipes build.
[macos]
setup:
    rustup target add aarch64-apple-darwin x86_64-apple-darwin

# Redraw the app icons from packaging/make_icon.py: edgehop.icns for macOS and edgehop.ico for Windows.
[macos]
icon:
    #!/usr/bin/env bash
    set -euo pipefail
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    python3 -I packaging/make_icon.py png "$work/icon.png"
    set="$work/edgehop.iconset"
    mkdir "$set"
    for size in 16 32 128 256 512; do
        sips -z $size $size "$work/icon.png" --out "$set/icon_${size}x${size}.png" >/dev/null
        sips -z $((size * 2)) $((size * 2)) "$work/icon.png" --out "$set/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$set" -o packaging/macos/edgehop.icns
    python3 -I packaging/make_icon.py ico packaging/windows/edgehop.ico
    echo "Wrote packaging/macos/edgehop.icns and packaging/windows/edgehop.ico"

# Build edgehop.app for one architecture: arm64 (Apple silicon) or x64 (Intel).
[macos]
bundle arch=(if arch() == "x86_64" { "x64" } else { "arm64" }):
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ arch }}" in
        arm64) triple=aarch64-apple-darwin ;;
        x64) triple=x86_64-apple-darwin ;;
        *) echo "arch must be arm64 or x64, not {{ arch }}" >&2; exit 1 ;;
    esac
    cargo build --release --locked --target "$triple"
    app="{{ dist }}/{{ arch }}/edgehop.app"
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp packaging/macos/edgehop.icns "$app/Contents/Resources/"
    cp "target/$triple/release/edgehop" "target/$triple/release/edgehop-tray" "$app/Contents/MacOS/"
    cp packaging/macos/Info.plist "$app/Contents/Info.plist"
    plutil -replace CFBundleShortVersionString -string "{{ version }}" "$app/Contents/Info.plist"
    plutil -replace CFBundleVersion -string "{{ version }}" "$app/Contents/Info.plist"
    if [ "{{ sign_id }}" = "-" ]; then
        codesign --force --deep --sign - "$app"
    else
        # Sign the programs before the bundle. Notarization requires the
        # hardened runtime and a secure timestamp.
        for exe in edgehop-tray edgehop; do
            codesign --force --options runtime --timestamp --sign "{{ sign_id }}" "$app/Contents/MacOS/$exe"
        done
        codesign --force --options runtime --timestamp --sign "{{ sign_id }}" "$app"
    fi
    codesign --verify --deep --strict "$app"
    echo "Built $app"

# Build edgehop.app for one architecture, notarize it with Apple and staple the ticket.
[macos]
notarize arch=(if arch() == "x86_64" { "x64" } else { "arm64" }): (bundle arch)
    #!/usr/bin/env bash
    set -euo pipefail
    app="{{ dist }}/{{ arch }}/edgehop.app"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    ditto -c -k --norsrc --noextattr --noacl --keepParent "$app" "$work/edgehop.zip"
    xcrun notarytool submit "$work/edgehop.zip" --keychain-profile "{{ notary_profile }}" --wait --output-format json > "$work/result.json"
    status="$(plutil -extract status raw "$work/result.json")"
    if [ "$status" != "Accepted" ]; then
        id="$(plutil -extract id raw "$work/result.json")"
        echo "Notarization status: $status" >&2
        xcrun notarytool log "$id" --keychain-profile "{{ notary_profile }}" >&2
        exit 1
    fi
    xcrun stapler staple "$app"
    spctl --assess --type exec --verbose=2 "$app"
    echo "Notarized $app"

# Build and notarize edgehop.app for both architectures and zip each with a checksum.
[macos]
package-mac: (notarize "arm64") (notarize "x64")
    #!/usr/bin/env bash
    set -euo pipefail
    for arch in arm64 x64; do
        name="edgehop-v{{ version }}-macos-$arch"
        stage="{{ dist }}/$name"
        rm -rf "$stage" "{{ dist }}/$name.zip"
        mkdir -p "$stage"
        cp -R "{{ dist }}/$arch/edgehop.app" "$stage/"
        cp README.md LICENSE "$stage/"
        # ditto keeps the bundle's permissions and symlinks. Leave out
        # Finder metadata, which zips as ._ files.
        ditto -c -k --norsrc --noextattr --noacl --keepParent "$stage" "{{ dist }}/$name.zip"
        (cd "{{ dist }}" && shasum -a 256 "$name.zip" > "$name.zip.sha256")
        echo "Packaged {{ dist }}/$name.zip"
    done

# Upload the macOS zips to the GitHub release for this version. The release must exist.
[macos]
upload-mac: package-mac
    gh release upload "v{{ version }}" {{ dist }}/edgehop-v{{ version }}-macos-*.zip {{ dist }}/edgehop-v{{ version }}-macos-*.zip.sha256

# Build the Windows installer with Inno Setup and write its checksum.
[windows]
[script("powershell.exe", "-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File")]
[extension(".ps1")]
package-win:
    $ErrorActionPreference = 'Stop'
    # An explicit target builds into its own folder, so a copy running from
    # target\release doesn't block the build.
    cargo build --release --locked --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    # Inno Setup's compiler: $env:ISCC, then PATH, then the usual install folders.
    $iscc = @(
        $env:ISCC
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) { throw 'ISCC.exe not found. Install Inno Setup 6 (winget install JRSoftware.InnoSetup) or set $env:ISCC.' }
    $root = (Get-Location).Path
    $dist = Join-Path $root '{{ dist }}'
    New-Item -ItemType Directory -Force $dist | Out-Null
    & $iscc /Q "/DAppVersion={{ version }}" "/DBinDir=$root\target\x86_64-pc-windows-msvc\release" "/DRootDir=$root" "/O$dist" packaging\windows\edgehop.iss
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $name = 'edgehop-v{{ version }}-windows-x64-setup.exe'
    $hash = (Get-FileHash -Algorithm SHA256 (Join-Path $dist $name)).Hash.ToLower()
    # The same format as shasum, so `sha256sum -c` checks it.
    [IO.File]::WriteAllText((Join-Path $dist "$name.sha256"), "$hash  $name`n")
    Write-Output "Packaged {{ dist }}/$name"

# Upload the Windows installer to the GitHub release for this version. The release must exist.
[windows]
upload-win: package-win
    gh release upload "v{{ version }}" {{ dist }}/edgehop-v{{ version }}-windows-x64-setup.exe {{ dist }}/edgehop-v{{ version }}-windows-x64-setup.exe.sha256

# Delete build output.
clean:
    cargo clean

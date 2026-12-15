# Run `just` to list the recipes.

version := `sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1`
dist := "target/dist"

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
    mkdir -p "$app/Contents/MacOS"
    cp "target/$triple/release/edgehop" "target/$triple/release/edgehop-tray" "$app/Contents/MacOS/"
    cp packaging/macos/Info.plist "$app/Contents/Info.plist"
    plutil -replace CFBundleShortVersionString -string "{{ version }}" "$app/Contents/Info.plist"
    plutil -replace CFBundleVersion -string "{{ version }}" "$app/Contents/Info.plist"
    # Ad hoc: macOS requires a signature on Apple silicon. This isn't a
    # Developer ID signature, so downloads still need approval.
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict "$app"
    echo "Built $app"

# Build edgehop.app for both architectures and zip each with a checksum.
[macos]
package-mac: (bundle "arm64") (bundle "x64")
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

# Delete build output.
clean:
    cargo clean

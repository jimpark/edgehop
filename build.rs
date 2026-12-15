//! On Windows, embed the app icon and version information in both programs,
//! so File Explorer, shortcuts and Task Manager show them.
//!
//! winresource compiles the resource with `rc.exe` from the Windows SDK on
//! Windows, and with `llvm-rc` when cross-compiling. Set `RC_PATH` to use
//! another compiler.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/windows/edgehop.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("packaging/windows/edgehop.ico")
        .set("ProductName", "edgehop")
        .set("FileDescription", "edgehop");
    if let Err(e) = res.compile() {
        panic!("can't embed the Windows icon: {e}");
    }
}

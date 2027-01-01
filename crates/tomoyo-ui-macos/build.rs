use std::path::PathBuf;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=src/macos_bridge.m");
    println!("cargo:rerun-if-changed=src/macos_render.m");
    println!("cargo:rerun-if-changed=src/macos_pin.m");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR missing"));
    let obj = out_dir.join("macos_bridge.o");
    let obj_render = out_dir.join("macos_render.o");
    let obj_pin = out_dir.join("macos_pin.o");
    let archive = out_dir.join("libtomoyo_ui_macos_objc.a");

    for (src, dst) in [
        ("src/macos_bridge.m", &obj),
        ("src/macos_render.m", &obj_render),
        ("src/macos_pin.m", &obj_pin),
    ] {
        let cc = Command::new("clang")
            .args(["-O2", "-fPIC", "-fobjc-arc", "-Wall", "-Wextra", "-Werror", "-c", src, "-o"])
            .arg(dst)
            .status()
            .expect("failed to invoke clang for macOS bridge");
        assert!(cc.success(), "clang failed compiling {src}");
    }

    let _ = std::fs::remove_file(&archive);
    let ar = Command::new("ar")
        .arg("rcs")
        .arg(&archive)
        .arg(&obj)
        .arg(&obj_render)
        .arg(&obj_pin)
        .status()
        .expect("failed to invoke ar for macOS bridge");
    assert!(ar.success(), "ar failed archiving libtomoyo_ui_macos_objc.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=tomoyo_ui_macos_objc");
    for fw in ["AppKit", "Carbon", "CoreGraphics", "CoreText", "WebKit", "QuartzCore", "ApplicationServices"] {
        println!("cargo:rustc-link-lib=framework={fw}");
    }
}

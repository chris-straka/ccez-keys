#[cfg(target_os = "macos")]
fn build_menu() {
    use std::env;
    use std::path::PathBuf;
    use std::process::Command;

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("unsupported Mac architecture: {other}"),
    };
    let source = "mac/KeyboardMenu.swift";
    println!("cargo:rerun-if-changed={source}");
    let status = Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-emit-library", "-static", "-O"])
        .args(["-target", &format!("{arch}-apple-macosx26.0"), source, "-o"])
        .arg(out.join("libkeyboard_menu.a"))
        .status()
        .expect("run swiftc to build the keyboard menu");
    assert!(status.success(), "Swift keyboard menu build failed");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=keyboard_menu");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rustc-link-lib=framework=NaturalLanguage");
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
}

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_menu();
    }
}

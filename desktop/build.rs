fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=mac/KeyboardMenu.m");
        println!("cargo:rustc-link-lib=framework=Carbon");
        cc::Build::new().file("mac/KeyboardMenu.m").flag("-fobjc-arc").compile("keyboard_menu");
    }
}

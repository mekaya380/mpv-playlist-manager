fn main() {
    slint_build::compile("ui/appwindow.slint").unwrap();

    println!("cargo:rerun-if-changed=assets/mpv-playlist-manager.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        winres::WindowsResource::new()
            .set_icon("assets/mpv-playlist-manager.ico")
            .compile()
            .expect("failed to embed Windows application icon");
    }
}

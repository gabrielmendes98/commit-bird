fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let mut build = cc::Build::new();
        for file in ["src/macos/windows.m", "src/macos/services.m", "src/macos/meeting.m"] {
            println!("cargo:rerun-if-changed={file}");
            build.file(file);
        }
        build.flag("-fobjc-arc").compile("commit_bird_macos");
        for framework in [
            "AppKit",
            "ApplicationServices",
            "AVFoundation",
            "CoreGraphics",
            "CoreAudio",
            "Foundation",
            "ServiceManagement",
            "Speech",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}

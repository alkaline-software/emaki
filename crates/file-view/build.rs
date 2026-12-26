//! An icon added to the folder is one the build does not know to look for: without this it is left out until something else in the crate changes. And the one file of Swift (`src/hear.swift`), which Rust has no way to write: the system's transcriber and translator have an interface in Swift alone. Where it cannot be built (another system, an older Xcode) the product is without subtitles and says nothing of them (`cfg(hears)`).
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src/hear.swift");
    println!("cargo:rustc-check-cfg=cfg(hears)");
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    if of("CARGO_CFG_TARGET_OS") != "macos" || !cfg!(target_os = "macos") {
        return;
    }
    let arch = if of("CARGO_CFG_TARGET_ARCH") == "aarch64" { "arm64" } else { "x86_64" };
    let out = PathBuf::from(of("OUT_DIR"));
    // The oldest system the products run on: what is newer is asked for as it runs.
    let built = Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-O", "-emit-library", "-static", "-module-name", "Hear", "-runtime-compatibility-version", "none", "-target", &format!("{arch}-apple-macos14.0"), "src/hear.swift", "-o"])
        .arg(out.join("libhear.a"))
        .output();
    let sdk = Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]).output();
    match (built, sdk) {
        (Ok(built), Ok(sdk)) if built.status.success() && sdk.status.success() => {
            let swift = PathBuf::from(String::from_utf8_lossy(&sdk.stdout).trim()).join("usr/lib/swift");
            // Rust links for macOS 11 where nothing else is said, and there this library is beside the app. Its own words for the linker with that taken out: it is the system's, where it has been since macOS 12.
            let tasks = "libswift_Concurrency.tbd";
            if let Ok(words) = std::fs::read_to_string(swift.join(tasks)) {
                let own: String = words.split(", ").map(|w| w.split('\'').map(|s| if s.starts_with("$ld$previous$") { "_none" } else { s }).collect::<Vec<_>>().join("'")).collect::<Vec<_>>().join(", ");
                let _ = std::fs::write(out.join(tasks), own);
            }
            println!("cargo:rustc-cfg=hears");
            println!("cargo:rustc-link-search=native={}", out.display());
            println!("cargo:rustc-link-search=native={}", swift.display());
            println!("cargo:rustc-link-lib=static=hear");
        }
        (Ok(built), _) if !built.status.success() => println!("cargo:warning=no subtitles in this build: {}", String::from_utf8_lossy(&built.stderr).lines().find(|l| l.contains("error")).unwrap_or("hear.swift could not be built")),
        _ => println!("cargo:warning=no subtitles in this build: there is no swiftc"),
    }
}

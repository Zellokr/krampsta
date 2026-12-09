//! Embeds Krampsta's icon (`krampsta.ico`, rendered from `krampsta.svg`) in the Windows
//! executable. On other systems it does nothing; on Windows without a resource compiler the
//! build still succeeds, only without the icon, and says so.
//!
//! It also gives the main thread on Windows the 8 MiB stack it has on Linux and macOS. Rune
//! builds, lays out and paints the view on that thread, and Windows' default of 1 MiB ran out in
//! about one start in five (`thread 'main' has overflowed its stack`); 2 MiB was already enough.

/// The main thread's stack on Linux and macOS, which Windows only reserves when asked.
const MAIN_STACK: u32 = 8 * 1024 * 1024;

fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo:rerun-if-changed=krampsta.rc");
    println!("cargo:rerun-if-changed=krampsta.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg-bins=/STACK:{MAIN_STACK}"),
            Ok("gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,{MAIN_STACK}"),
            _ => println!("cargo:warning=krampsta.exe keeps the default 1 MiB main stack on this toolchain"),
        }
    }
    let result = embed_resource::compile("krampsta.rc", embed_resource::NONE);
    if let embed_resource::CompilationResult::NotAttempted(why) = &result {
        println!("cargo:warning=krampsta.exe is built without its icon: {why}");
    }
    result.manifest_optional()
}

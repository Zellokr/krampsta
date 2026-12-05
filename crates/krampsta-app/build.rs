//! Embeds Krampsta's icon (`krampsta.ico`, rendered from `krampsta.svg`) in the Windows
//! executable. On other systems it does nothing; on Windows without a resource compiler the
//! build still succeeds, only without the icon, and says so.

fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo:rerun-if-changed=krampsta.rc");
    println!("cargo:rerun-if-changed=krampsta.ico");
    let result = embed_resource::compile("krampsta.rc", embed_resource::NONE);
    if let embed_resource::CompilationResult::NotAttempted(why) = &result {
        println!("cargo:warning=krampsta.exe is built without its icon: {why}");
    }
    result.manifest_optional()
}

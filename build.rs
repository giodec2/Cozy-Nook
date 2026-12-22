fn main() {
    println!("cargo:rerun-if-changed=assets/cozy-nook.ico");
    println!("cargo:rerun-if-changed=cozy-nook.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("cozy-nook.rc", embed_resource::NONE)
            .manifest_required()
            .expect("compile the Windows app icon");
    }
}

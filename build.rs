fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/settings.rc");
        println!("cargo:rerun-if-changed=assets/app.manifest");
        println!("cargo:rerun-if-changed=assets/hanasu.ico");
        embed_resource::compile("assets/settings.rc", embed_resource::NONE)
            .manifest_required()
            .expect("compile the Windows app resources");
    }
}

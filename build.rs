fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/settings.rc");
        println!("cargo:rerun-if-changed=assets/app.manifest");
        println!("cargo:rerun-if-changed=assets/hanasu.ico");
        let version = env!("CARGO_PKG_VERSION");
        let number = format!(
            "{},{},{},0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        let defines = [
            format!("HANASU_VERSION={number}"),
            format!("HANASU_VERSION_TEXT=\"{version}\""),
        ];
        embed_resource::compile("assets/settings.rc", defines)
            .manifest_required()
            .expect("compile the Windows app resources");
    }
}

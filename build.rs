fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/nuit.rc");
        println!("cargo:rerun-if-changed=assets/nuit.ico");

        embed_resource::compile("assets/nuit.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Failed to embed the Nuit application icon");
    }
}

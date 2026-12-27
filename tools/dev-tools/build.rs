fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/devtools.ico");
    println!("cargo:rerun-if-changed=assets/icon-64.rgba");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
}

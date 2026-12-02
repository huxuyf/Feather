fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let resource = embed_resource::compile("assets/app.rc", embed_resource::NONE);
        let _ = resource.manifest_optional();
    }
}

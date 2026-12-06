fn main() {
    embed_resource::compile("src/icon/app.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}

fn main() {
    let cfg = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_edition((1, 19))
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations("lang");
    slint_build::compile_with_config("ui/main.slint", cfg).expect("la interfaz no compila");
    println!("cargo::rerun-if-changed=lang");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../packaging/icons/ender-launcher.ico")
        .set("ProductName", "Ender Launcher")
        .set_manifest_file("../../packaging/windows/app.manifest")
        .compile()
        .expect("recursos de Windows");
}

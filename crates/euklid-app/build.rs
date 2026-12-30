use std::fmt::Write;

fn main() {
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config).unwrap();
    // The file and folder symbols, by name.
    let root = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/symbols/icons");
    let mut out = String::from("pub const SYMBOLS: &[(&str, &[u8])] = &[\n");
    for folder in ["files", "folders"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(folder)).unwrap().map(|e| e.unwrap().path()).collect();
        paths.sort();
        for p in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "svg")) {
            writeln!(out, "({:?}, include_bytes!({:?})),", p.file_stem().unwrap().to_str().unwrap(), p.to_str().unwrap()).unwrap();
        }
    }
    out += "];\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("symbols.rs"), out).unwrap();
    println!("cargo:rerun-if-changed=assets");

    // Documents and code nest, and Windows gives a program's first thread one megabyte: as much as elsewhere instead.
    match (std::env::var("CARGO_CFG_WINDOWS").is_ok(), std::env::var("CARGO_CFG_TARGET_ENV").as_deref()) {
        (true, Ok("msvc")) => println!("cargo:rustc-link-arg-bins=/STACK:8388608"),
        (true, _) => println!("cargo:rustc-link-arg-bins=-Wl,--stack,8388608"),
        _ => {}
    }

    // The icon and the version that Explorer shows.
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/app/euklid-editor.ico");
        r.set("ProductName", "Euklid Editor (Rust preview)");
        r.set("FileDescription", "Euklid Editor (Rust preview)");
        r.set("LegalCopyright", "GPL-3.0-or-later");
        r.compile().unwrap();
    }
}

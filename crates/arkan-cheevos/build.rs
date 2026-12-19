//! Compila a rcheevos (C, licença MIT), que fica em `rcheevos/` sem alterações.

use std::path::Path;

fn main() {
    let root = Path::new("rcheevos");
    let mut build = cc::Build::new();
    build
        .include(root.join("include"))
        .include(root.join("src"))
        // libretro.h mínimo, pedido pelo rc_libretro.c
        .include("csrc")
        .define("RC_CLIENT_SUPPORTS_HASH", None)
        .warnings(false);
    // mesmo macOS mínimo do Rust (11.0): sem isso o C sai para a versão do SDK e o linker avisa
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") && std::env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
        build.flag("-mmacosx-version-min=11.0");
    }
    // Fica de fora: integração com o RAIntegration (só Windows) e clientes externos.
    // O rc_libretro.c entra: é o mesmo mapeamento de memória que o RetroArch usa.
    let skip = ["rc_client_raintegration.c", "rc_client_external.c"];
    for dir in ["src", "src/rapi", "src/rcheevos", "src/rhash"] {
        for entry in std::fs::read_dir(root.join(dir)).expect("pasta da rcheevos") {
            let p = entry.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.extension().is_some_and(|e| e == "c") && !skip.contains(&name.as_str()) {
                build.file(&p);
            }
        }
    }
    build.file("csrc/hash.c");
    build.file("csrc/award.c");
    build.compile("rcheevos");
    println!("cargo:rerun-if-changed=rcheevos");
    println!("cargo:rerun-if-changed=csrc");
}

//! Compila a rcheevos (C, licença MIT), que fica em `rcheevos/` sem alterações.

use std::path::Path;

fn main() {
    let root = Path::new("rcheevos");
    let mut build = cc::Build::new();
    build
        .include(root.join("include"))
        .include(root.join("src"))
        .define("RC_CLIENT_SUPPORTS_HASH", None)
        .warnings(false);
    // Fica de fora: integração com o RAIntegration (só Windows), clientes externos
    // e o rc_libretro (o Arkan lê a memória do core por conta própria).
    let skip = ["rc_client_raintegration.c", "rc_client_external.c", "rc_libretro.c"];
    for dir in ["src", "src/rapi", "src/rcheevos", "src/rhash"] {
        for entry in std::fs::read_dir(root.join(dir)).expect("pasta da rcheevos") {
            let p = entry.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.extension().is_some_and(|e| e == "c") && !skip.contains(&name.as_str()) {
                build.file(&p);
            }
        }
    }
    build.compile("rcheevos");
    println!("cargo:rerun-if-changed=rcheevos");
}

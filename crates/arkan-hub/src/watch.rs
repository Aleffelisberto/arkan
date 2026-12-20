//! "Abrir o Arkan pelo controle": registra o `arkan-watch` para abrir junto com o sistema e o
//! inicia na hora. Ele mesmo sai quando a opção é desligada (relê o `config.json`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// O `arkan-watch` que vem ao lado do hub (no `.app`, em `Contents/MacOS`).
pub fn exe() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let p = me.with_file_name(if cfg!(windows) { "arkan-watch.exe" } else { "arkan-watch" });
    p.is_file().then_some(p)
}

/// Liga ou desliga. Chamar depois de gravar o `config.json`: o arkan-watch confere lá.
pub fn apply(on: bool, data: &Path, port: u16) -> Result<(), String> {
    let Some(exe) = exe() else {
        if on {
            return Err("esta instalação do Arkan não trouxe o arkan-watch".into());
        }
        return arkan_library::autostart::set(None);
    };
    if !on {
        return arkan_library::autostart::set(None);
    }
    let args = vec!["--data".to_string(), data.to_string_lossy().into_owned(), "--port".to_string(), port.to_string()];
    arkan_library::autostart::set(Some((&exe, &args)))?;
    start(&exe, &args);
    Ok(())
}

/// Inicia solto do hub: fechar o Arkan não fecha o arkan-watch. Se já houver um rodando, o
/// novo percebe e sai.
fn start(exe: &Path, args: &[String]) {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    if let Err(e) = cmd.spawn() {
        eprintln!("não deu para iniciar o arkan-watch: {e}");
    }
}

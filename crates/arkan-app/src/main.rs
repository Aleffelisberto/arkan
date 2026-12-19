//! App do Arkan: uma janela nativa com a interface do hub dentro (WebView do sistema),
//! sem navegador.
//!
//! - Sobe o `arkan-hub` (que fica ao lado deste executável) com `--no-open` e o
//!   encerra ao sair. Se já houver um hub na porta, usa esse.
//! - Grava a posição e o tamanho da janela em `<dados>/window.json`; o hub passa isso
//!   ao jogo (`--window`), que abre exatamente por cima. Enquanto o jogo roda, a
//!   janela do app some; quando o jogo fecha, ela volta no mesmo lugar.
//! - No `.app` (scripts/macos-app.sh), a interface fica em `Contents/Resources/ui`.

//!
//! Por enquanto só no macOS: no Linux o hub abre no navegador (o WebView de lá pede GTK e
//! WebKitGTK, que o resto do Arkan não precisa).

#[cfg(target_os = "macos")]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    mac::main();
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("o app do Arkan por enquanto é só para macOS: rode o arkan-hub, que abre no navegador");
        std::process::exit(1);
    }
}

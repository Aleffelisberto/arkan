//! Programa que abre junto com o sistema, ao entrar na conta: usado pelo `arkan-watch`, que
//! fica ouvindo o controle para abrir o Arkan com ⌂ três vezes.
//!
//! - macOS: um LaunchAgent em `~/Library/LaunchAgents` (aparece em Ajustes › Geral › Itens
//!   de Início como item em segundo plano).
//! - Linux: um `.desktop` em `~/.config/autostart` (padrão do freedesktop: GNOME, KDE, XFCE...).
//! - Windows: o valor `ArkanWatch` em `HKCU\...\CurrentVersion\Run`.

use std::path::Path;

/// Nome do LaunchAgent e do .desktop (no Windows, o valor `ArkanWatch`).
#[cfg(unix)]
const ID: &str = "dev.arkan.watch";

/// Liga (`Some((programa, argumentos))`) ou desliga (`None`) a abertura junto com o sistema.
pub fn set(cmd: Option<(&Path, &[String])>) -> Result<(), String> {
    imp::set(cmd).map_err(|e| format!("não deu para abrir junto com o sistema: {e}"))
}

/// Grava só se o conteúdo mudou. O hub chama `set` toda vez que abre; no macOS, regravar o
/// LaunchAgent (mesmo igual) faz o sistema avisar de novo "arkan-watch pode rodar em segundo
/// plano", ao abrir o Arkan e no login seguinte.
#[cfg(unix)]
fn write_if_changed(p: &Path, body: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(p).is_ok_and(|old| old == body) {
        return Ok(());
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(p, body)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::ID;
    use std::path::{Path, PathBuf};

    fn plist() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/LaunchAgents").join(format!("{ID}.plist")))
    }

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    pub fn set(cmd: Option<(&Path, &[String])>) -> std::io::Result<()> {
        let Some(p) = plist() else { return Ok(()) };
        let Some((exe, args)) = cmd else {
            return match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        };
        let mut prog = format!("<string>{}</string>", xml(&exe.to_string_lossy()));
        for a in args {
            prog.push_str(&format!("<string>{}</string>", xml(a)));
        }
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{ID}</string>
  <key>ProgramArguments</key><array>{prog}</array>
  <key>RunAtLoad</key><true/>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
        );
        super::write_if_changed(&p, &body)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::ID;
    use std::path::{Path, PathBuf};

    fn desktop() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("autostart").join(format!("{ID}.desktop")))
    }

    /// Argumento do `Exec=` entre aspas, como pede a especificação do .desktop.
    pub(super) fn quote(s: &str) -> String {
        let mut out = String::from("\"");
        for c in s.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                out.push('\\');
            }
            if c == '%' {
                out.push('%');
            }
            out.push(c);
        }
        out.push('"');
        out
    }

    pub fn set(cmd: Option<(&Path, &[String])>) -> std::io::Result<()> {
        let Some(p) = desktop() else { return Ok(()) };
        let Some((exe, args)) = cmd else {
            return match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        };
        let mut exec = quote(&exe.to_string_lossy());
        for a in args {
            exec.push(' ');
            exec.push_str(&quote(a));
        }
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Arkan (controle)\nComment=Abre o Arkan com o botão central do controle\nExec={exec}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
        );
        super::write_if_changed(&p, &body)
    }
}

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use windows::core::w;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

    const RUN: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: windows::core::PCWSTR = w!("ArkanWatch");

    /// Argumento entre aspas para a linha de comando do Windows (barras antes de aspas dobram).
    fn quote(s: &str) -> String {
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in s.chars() {
            if c == '\\' {
                slashes += 1;
                continue;
            }
            let n = if c == '"' { slashes * 2 + 1 } else { slashes };
            out.extend(std::iter::repeat_n('\\', n));
            slashes = 0;
            out.push(c);
        }
        // barras no fim dobram: a aspa que fecha não pode ficar escapada
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
        out
    }

    pub fn set(cmd: Option<(&Path, &[String])>) -> std::io::Result<()> {
        let Some((exe, args)) = cmd else {
            // SAFETY: chaves e nomes constantes; apagar o que não existe só devolve erro
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) };
            return Ok(());
        };
        let mut line = quote(&exe.to_string_lossy());
        for a in args {
            line.push(' ');
            line.push_str(&quote(a));
        }
        let wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
        // SAFETY: o buffer vive até o fim da chamada e o tamanho é o dele, em bytes, com o zero final
        let r = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32)
        };
        if r.is_ok() {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(r.0 as i32))
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod imp {
    use std::path::Path;
    /// Outros sistemas: não tem.
    pub fn set(_: Option<(&Path, &[String])>) -> std::io::Result<()> {
        Err(std::io::Error::other("este sistema não tem"))
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn same_content_is_not_rewritten() {
        let dir = std::env::temp_dir().join(format!("arkan-autostart-{}", std::process::id()));
        let p = dir.join("item");
        super::write_if_changed(&p, "a").unwrap();
        let t = std::fs::metadata(&p).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        super::write_if_changed(&p, "a").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), t);
        super::write_if_changed(&p, "b").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_quoting() {
        assert_eq!(super::imp::quote("/opt/Arkan Jogos/arkan-watch"), "\"/opt/Arkan Jogos/arkan-watch\"");
        assert_eq!(super::imp::quote("a\"b$c%d"), "\"a\\\"b\\$c%%d\"");
    }
}

//! Volume do computador (a saída de som padrão), para mudar do sofá: no menu do jogo e no
//! menu rápido do hub. É o mesmo volume da barra do sistema, então mexe também na música
//! que estiver tocando em outro programa (para só o jogo, há o `Video.game_volume`).
//!
//! - macOS: `osascript` (volume de saída do sistema, de 0 a 100).
//! - Windows: `IAudioEndpointVolume` do dispositivo de saída padrão (o mesmo da barra de
//!   tarefas).
//! - Linux: `wpctl` (PipeWire), senão `pactl` (PulseAudio), senão `amixer` (ALSA).
//!
//! Ler e mudar levam alguns milissegundos (o `osascript` uns 50): `set_async` manda para uma
//! thread que aplica só o último pedido, para segurar ◀ ▶ não enfileirar dezenas de mudanças.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

/// Volume atual de 0 a 100 (`None`: o sistema não disse).
pub fn get() -> Option<u8> {
    imp::get().map(|v| v.min(100))
}

/// Muda o volume (e tira do mudo se for maior que zero). Devolve se deu certo.
pub fn set(v: u8) -> bool {
    imp::set(v.min(100))
}

/// `set` numa thread, aplicando só o pedido mais recente.
pub fn set_async(v: u8) {
    static TX: OnceLock<Mutex<Sender<u8>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = channel::<u8>();
        std::thread::spawn(move || {
            while let Ok(mut v) = rx.recv() {
                // pula os que chegaram enquanto o anterior era aplicado
                while let Ok(n) = rx.try_recv() {
                    v = n;
                }
                set(v);
            }
        });
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(v);
}

/// Próximo passo de 5 em 5 a partir de `v` (que pode estar fora da grade, ex.: 37 → 40 ou 35).
pub fn step(v: u8, up: bool) -> u8 {
    let v = v.min(100) as i32;
    let next = if up { (v / 5 + 1) * 5 } else { (v + 4) / 5 * 5 - 5 };
    next.clamp(0, 100) as u8
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;

    fn osascript(script: &str) -> Option<String> {
        let out = Command::new("/usr/bin/osascript").args(["-e", script]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn get() -> Option<u8> {
        // "missing value" quando a saída não tem volume (ex.: alguns monitores HDMI)
        osascript("output volume of (get volume settings)")?.parse().ok()
    }

    pub fn set(v: u8) -> bool {
        let script = if v == 0 { "set volume output volume 0".to_string() } else { format!("set volume output volume {v} without output muted") };
        osascript(&script).is_some()
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::process::Command;

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(cmd).args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Primeiro número seguido de "%" (saída do pactl e do amixer).
    pub(super) fn first_pct(s: &str) -> Option<u8> {
        let i = s.find('%')?;
        let digits: String = s[..i].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
        digits.parse::<u32>().ok().map(|v| v.min(100) as u8)
    }

    /// "Volume: 0.40" (e " [MUTED]" no fim) do wpctl.
    pub(super) fn wpctl_pct(s: &str) -> Option<u8> {
        let v: f32 = s.split_whitespace().nth(1)?.parse().ok()?;
        Some((v * 100.0).round().clamp(0.0, 100.0) as u8)
    }

    pub fn get() -> Option<u8> {
        if let Some(v) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).and_then(|s| wpctl_pct(&s)) {
            return Some(v);
        }
        if let Some(v) = run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]).and_then(|s| first_pct(&s)) {
            return Some(v);
        }
        run("amixer", &["sget", "Master"]).and_then(|s| first_pct(&s))
    }

    pub fn set(v: u8) -> bool {
        let pct = format!("{v}%");
        let frac = format!("{:.2}", v as f32 / 100.0);
        if run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &frac]).is_some() {
            if v > 0 {
                let _ = run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
            }
            return true;
        }
        if run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pct]).is_some() {
            if v > 0 {
                let _ = run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "0"]);
            }
            return true;
        }
        let on = if v > 0 { "unmute" } else { "mute" };
        run("amixer", &["-q", "sset", "Master", &pct, on]).is_some()
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn endpoint() -> Option<IAudioEndpointVolume> {
        // SAFETY: chamadas COM comuns; o CoInitializeEx repetido na mesma thread só devolve
        // S_FALSE (ou RPC_E_CHANGED_MODE, se a thread já era STA), e as duas servem.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn get() -> Option<u8> {
        let ep = endpoint()?;
        // SAFETY: interface válida acabada de obter
        let v = unsafe { ep.GetMasterVolumeLevelScalar() }.ok()?;
        Some((v * 100.0).round().clamp(0.0, 100.0) as u8)
    }

    pub fn set(v: u8) -> bool {
        let Some(ep) = endpoint() else { return false };
        // SAFETY: interface válida; o contexto de evento nulo é aceito pela API
        unsafe {
            let ok = ep.SetMasterVolumeLevelScalar(v as f32 / 100.0, std::ptr::null()).is_ok();
            if v > 0 {
                let _ = ep.SetMute(false, std::ptr::null());
            }
            ok
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod imp {
    /// Outros sistemas: não tem (o item some do menu).
    pub fn get() -> Option<u8> {
        None
    }
    pub fn set(_: u8) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_of_five() {
        assert_eq!(step(37, true), 40);
        assert_eq!(step(37, false), 35);
        assert_eq!(step(40, true), 45);
        assert_eq!(step(40, false), 35);
        assert_eq!(step(0, false), 0);
        assert_eq!(step(100, true), 100);
        assert_eq!(step(2, false), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_outputs() {
        assert_eq!(imp::wpctl_pct("Volume: 0.40\n"), Some(40));
        assert_eq!(imp::wpctl_pct("Volume: 0.55 [MUTED]\n"), Some(55));
        assert_eq!(imp::first_pct("Volume: front-left: 32768 /  50% / -18.06 dB,"), Some(50));
        assert_eq!(imp::first_pct("  Front Left: Playback 40 [62%] [-12.00dB] [on]"), Some(62));
    }
}

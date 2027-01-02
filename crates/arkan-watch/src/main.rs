#![cfg_attr(windows, windows_subsystem = "windows")]
//! Fica ouvindo o controle com o Arkan fechado: o botão central (⌂) apertado três vezes
//! seguidas abre o Arkan, como num console que liga pelo controle.
//!
//! - Liga e desliga em Ajustes › Sistema (`pad_launch` no `config.json`). O hub registra este
//!   programa para abrir junto com o sistema (`arkan_library::autostart`) e o inicia na hora.
//! - Só um por vez: segura uma porta local (`LOCK_PORT`); um segundo sai sozinho.
//! - Com o Arkan aberto (o hub responde na porta), solta o controle por completo: lá o ⌂ é do
//!   Arkan, e um terceiro programa conversando com um controle no modo Switch (que recebe
//!   comandos de configuração de cada um) o fazia piscar e desconectar. Por isso quem lê o
//!   controle é um processo filho (`--listen`), que é encerrado quando o Arkan abre e
//!   recriado quando ele fecha.
//! - Relê o `config.json` a cada poucos segundos e sai quando a opção é desligada.
//!
//! Uso: `arkan-watch --data <pasta de dados> [--port 7878]`

use std::collections::VecDeque;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::io::{BufRead, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Porta que só marca "já tem um arkan-watch rodando" (nada conecta nela).
const LOCK_PORT: u16 = 47878;
/// As três batidas precisam caber nesse tempo.
const WINDOW: Duration = Duration::from_millis(1500);

/// Conta os apertos do ⌂: três dentro de `WINDOW` disparam (e zeram a contagem).
#[derive(Default)]
struct Triple(VecDeque<Instant>);

impl Triple {
    fn press(&mut self, now: Instant) -> bool {
        self.0.push_back(now);
        while self.0.front().is_some_and(|t| now.duration_since(*t) > WINDOW) {
            self.0.pop_front();
        }
        if self.0.len() >= 3 {
            self.0.clear();
            return true;
        }
        false
    }
}

fn enabled(data: &Path) -> bool {
    std::fs::read(data.join("config.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|c| c["pad_launch"].as_bool() == Some(true))
}

fn hub_up(port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)).is_ok()
}

fn sibling(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.with_file_name(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
    p.is_file().then_some(p)
}

/// Abre o Arkan: no Mac o `.app` em que este programa está (pelo `open`, que traz a janela
/// para a frente); nos outros, o hub, que abre a interface na janela de app do navegador.
fn launch(data: &Path, port: u16) {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        if let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
            let r = Command::new("/usr/bin/open")
                .arg("--env")
                .arg(format!("ARKAN_DATA={}", data.display()))
                .arg("--env")
                .arg(format!("ARKAN_PORT={port}"))
                .arg(app)
                .status();
            if let Err(e) = r {
                eprintln!("não deu para abrir {}: {e}", app.display());
            }
            return;
        }
        // fora do .app (desenvolvimento): o app ao lado, se houver
        if let Some(app) = sibling("arkan-app") {
            spawn(Command::new(app).env("ARKAN_DATA", data).env("ARKAN_PORT", port.to_string()));
            return;
        }
    }
    match sibling("arkan-hub") {
        Some(hub) => spawn(Command::new(hub).arg("--data").arg(data).arg("--port").arg(port.to_string())),
        None => eprintln!("o arkan-hub não está ao lado do arkan-watch"),
    }
}

/// Inicia solto deste processo: fechar o arkan-watch não fecha o Arkan.
fn spawn(cmd: &mut Command) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    if let Err(e) = cmd.spawn() {
        eprintln!("não deu para abrir o Arkan: {e}");
    }
}

fn main() {
    let mut a = pico_args::Arguments::from_env();
    if a.contains("--listen") {
        listen();
        return;
    }
    let data: PathBuf = match a.value_from_str("--data") {
        Ok(d) => d,
        Err(_) => {
            eprintln!("uso: arkan-watch --data <pasta de dados> [--port 7878]");
            std::process::exit(2);
        }
    };
    let port: u16 = a.opt_value_from_str("--port").ok().flatten().unwrap_or(7878);
    // um só: o segundo (o do login e o que o hub iniciou, por exemplo) sai aqui
    let Ok(_lock) = TcpListener::bind(("127.0.0.1", LOCK_PORT)) else { return };
    if !enabled(&data) {
        return;
    }
    let (tx, rx) = mpsc::channel::<()>();
    let mut child: Option<Child> = None;
    let mut triple = Triple::default();
    let mut quiet_until = Instant::now();
    let mut next_check = Instant::now();
    let mut next_hub = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_hub {
            next_hub = now + Duration::from_secs(1);
            match (hub_up(port), child.is_some()) {
                // Arkan aberto: solta o controle
                (true, true) => stop(&mut child),
                (false, false) => child = start_listener(&tx),
                _ => {}
            }
            // o filho caiu (controle sem acesso, por exemplo): tenta de novo na próxima volta
            if child.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some()) {
                child = None;
            }
        }
        if now >= next_check {
            next_check = now + Duration::from_secs(3);
            if !enabled(&data) {
                stop(&mut child);
                return;
            }
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(()) => {
                let now = Instant::now();
                if triple.press(now) && now >= quiet_until && !hub_up(port) {
                    stop(&mut child);
                    launch(&data, port);
                    // o Arkan leva alguns segundos para responder na porta
                    quiet_until = now + Duration::from_secs(15);
                    next_hub = quiet_until;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Inicia o filho que lê o controle; cada linha que ele escreve é um aperto do ⌂.
fn start_listener(tx: &mpsc::Sender<()>) -> Option<Child> {
    let exe = std::env::current_exe().ok()?;
    let mut c = Command::new(exe).arg("--listen").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = c.stdout.take()?;
    let tx = tx.clone();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines() {
            if line.is_err() || tx.send(()).is_err() {
                return;
            }
        }
    });
    Some(c)
}

fn stop(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// O filho: lê os controles e escreve uma linha por aperto do ⌂. Sai quando o pai some
/// (a entrada fecha) ou para de ler.
fn listen() {
    std::thread::spawn(|| {
        let mut buf = [0u8; 64];
        while matches!(std::io::stdin().read(&mut buf), Ok(n) if n > 0) {}
        std::process::exit(0);
    });
    let (tx, rx) = mpsc::channel::<()>();
    pads::spawn(tx);
    let mut out = std::io::stdout();
    while rx.recv().is_ok() {
        if writeln!(out, "home").and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

/// Manda um `()` a cada aperto do ⌂, de qualquer controle.
#[cfg(not(windows))]
mod pads {
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    pub fn spawn(tx: Sender<()>) {
        // Pro Controller e modo Switch no macOS: o gilrs lê errado, o arkan-pad lê pelo HID
        let t = tx.clone();
        // só o ⌂ interessa, que não muda de lugar: não precisa saber quais são GameSir
        arkan_pad::spawn(Vec::new(), move |e| {
            if let arkan_pad::Event::Button(gilrs::Button::Mode, true) = e {
                let _ = t.send(());
            }
        });
        std::thread::spawn(move || {
            let mut g = match gilrs::Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("sem acesso aos controles: {e}");
                    return;
                }
            };
            loop {
                while let Some(ev) = g.next_event_blocking(Some(Duration::from_secs(1))) {
                    let gp = g.gamepad(ev.id);
                    if arkan_pad::ours(gp.vendor_id(), gp.product_id()) {
                        continue;
                    }
                    if let gilrs::EventType::ButtonPressed(gilrs::Button::Mode, _) = ev.event {
                        if tx.send(()).is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
}

/// Windows: XInput (controles de Xbox e os que imitam um). O botão central só aparece na
/// `XInputGetStateEx`, que a DLL exporta sem nome, pelo número 100.
#[cfg(windows)]
mod pads {
    use std::sync::mpsc::Sender;
    use std::time::{Duration, Instant};
    use windows::core::{w, PCSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    #[repr(C)]
    #[derive(Default)]
    struct State {
        packet: u32,
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
    }

    type GetStateEx = unsafe extern "system" fn(u32, *mut State) -> u32;
    const GUIDE: u16 = 0x0400;

    fn load() -> Option<GetStateEx> {
        // SAFETY: nomes de DLL do sistema; o ponteiro devolvido tem a assinatura da XInputGetStateEx
        unsafe {
            let lib = LoadLibraryW(w!("xinput1_4.dll")).or_else(|_| LoadLibraryW(w!("xinput1_3.dll"))).ok()?;
            let f = GetProcAddress(lib, PCSTR(100 as *const u8))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, GetStateEx>(f))
        }
    }

    pub fn spawn(tx: Sender<()>) {
        std::thread::spawn(move || {
            let Some(get) = load() else {
                eprintln!("XInput não encontrado");
                return;
            };
            let mut held = [false; 4];
            let mut connected = [true; 4];
            let mut next_scan = Instant::now();
            loop {
                let scan = Instant::now() >= next_scan;
                if scan {
                    // controle desligado: perguntar é lento, então só de 2 em 2 segundos
                    next_scan = Instant::now() + Duration::from_secs(2);
                }
                for i in 0..4 {
                    if !connected[i] && !scan {
                        continue;
                    }
                    let mut st = State::default();
                    // SAFETY: `st` tem o layout de XINPUT_STATE e vive durante a chamada
                    let ok = unsafe { get(i as u32, &mut st) } == 0;
                    connected[i] = ok;
                    let down = ok && st.buttons & GUIDE != 0;
                    if down && !held[i] && tx.send(()).is_err() {
                        return;
                    }
                    held[i] = down;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_quick_presses() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut t = Triple::default();
        assert!(!t.press(ms(0)));
        assert!(!t.press(ms(400)));
        assert!(t.press(ms(800)));
        // contagem zera depois de disparar
        assert!(!t.press(ms(900)));
        // devagar demais: o primeiro sai da janela
        let mut t = Triple::default();
        assert!(!t.press(ms(0)));
        assert!(!t.press(ms(1000)));
        assert!(!t.press(ms(1600)));
        assert!(t.press(ms(1900)));
    }
}
